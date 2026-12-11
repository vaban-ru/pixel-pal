//! Pure-Rust Direct2D Software WIC Renderer + DirectWrite + UpdateLayeredWindow blitter.
//! Zero GPU / VRAM usage in idle, native Windows typography + color emoji, crisp nearest-neighbor pixel art.

use std::ffi::c_void;
use windows::core::{PCWSTR, w};
use windows::Win32::Foundation::{HWND, POINT, SIZE};
use windows::Win32::Graphics::Direct2D::Common::{
    D2D1_ALPHA_MODE_PREMULTIPLIED, D2D1_COLOR_F, D2D1_FIGURE_BEGIN_FILLED,
    D2D1_FIGURE_BEGIN_HOLLOW, D2D1_FIGURE_END_CLOSED, D2D1_FIGURE_END_OPEN, D2D1_PIXEL_FORMAT,
    D2D_POINT_2F, D2D_RECT_F,
};
use windows::Win32::Graphics::Direct2D::{
    D2D1CreateFactory, ID2D1Bitmap, ID2D1Factory, ID2D1RenderTarget,
    D2D1_ANTIALIAS_MODE_ALIASED, D2D1_BITMAP_INTERPOLATION_MODE_LINEAR,
    D2D1_BITMAP_INTERPOLATION_MODE_NEAREST_NEIGHBOR,
    D2D1_BITMAP_PROPERTIES, D2D1_CAP_STYLE_ROUND, D2D1_DASH_STYLE_CUSTOM,
    D2D1_DRAW_TEXT_OPTIONS_CLIP, D2D1_DRAW_TEXT_OPTIONS_ENABLE_COLOR_FONT, D2D1_ELLIPSE,
    D2D1_FACTORY_TYPE_SINGLE_THREADED, D2D1_LINE_JOIN_ROUND, D2D1_RENDER_TARGET_PROPERTIES,
    D2D1_RENDER_TARGET_TYPE_SOFTWARE, D2D1_ROUNDED_RECT, D2D1_STROKE_STYLE_PROPERTIES,
};
use windows::Foundation::Numerics::Matrix3x2;
use windows::Win32::Graphics::DirectWrite::{
    DWriteCreateFactory, IDWriteFactory, IDWriteTextFormat, IDWriteTextLayout,
    DWRITE_FACTORY_TYPE_SHARED, DWRITE_FONT_STRETCH_NORMAL, DWRITE_FONT_STYLE_NORMAL,
    DWRITE_FONT_WEIGHT_BOLD, DWRITE_FONT_WEIGHT_NORMAL, DWRITE_FONT_WEIGHT_SEMI_BOLD,
    DWRITE_PARAGRAPH_ALIGNMENT_CENTER, DWRITE_PARAGRAPH_ALIGNMENT_NEAR,
    DWRITE_TEXT_ALIGNMENT_CENTER, DWRITE_TEXT_ALIGNMENT_LEADING, DWRITE_TEXT_ALIGNMENT_TRAILING,
    DWRITE_TEXT_METRICS, DWRITE_WORD_WRAPPING_NO_WRAP, DWRITE_WORD_WRAPPING_WRAP,
};
use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM;
use windows::Win32::Graphics::Gdi::{
    BitBlt, CreateCompatibleDC, CreateDIBSection, DeleteDC, DeleteObject, GdiAlphaBlend,
    SelectObject, AC_SRC_ALPHA, AC_SRC_OVER, BITMAPINFO, BITMAPINFOHEADER, BI_RGB, BLENDFUNCTION,
    DIB_RGB_COLORS, HBITMAP, HDC, HGDIOBJ, SRCCOPY,
};
use windows::Win32::Graphics::Imaging::{
    CLSID_WICImagingFactory, GUID_WICPixelFormat32bppPBGRA, IWICBitmap, IWICImagingFactory,
    WICBitmapCacheOnDemand, WICRect,
};
use windows::Win32::System::Com::{CoCreateInstance, CLSCTX_INPROC_SERVER};
use windows::Win32::UI::WindowsAndMessaging::{UpdateLayeredWindow, ULW_ALPHA};

#[derive(Clone, Copy, Debug)]
pub struct ColorF {
    pub r: f32,
    pub g: f32,
    pub b: f32,
    pub a: f32,
}

impl ColorF {
    pub const fn rgba(r: u8, g: u8, b: u8, a: u8) -> Self {
        Self {
            r: r as f32 / 255.0,
            g: g as f32 / 255.0,
            b: b as f32 / 255.0,
            a: a as f32 / 255.0,
        }
    }

    pub const fn rgb(r: u8, g: u8, b: u8) -> Self {
        Self::rgba(r, g, b, 255)
    }

    pub fn from_hex(hex: &str) -> Option<Self> {
        let h = hex.strip_prefix('#')?;
        if h.len() != 6 {
            return None;
        }
        let r = u8::from_str_radix(&h[0..2], 16).ok()?;
        let g = u8::from_str_radix(&h[2..4], 16).ok()?;
        let b = u8::from_str_radix(&h[4..6], 16).ok()?;
        Some(Self::rgb(r, g, b))
    }

    pub fn to_d2d(self) -> D2D1_COLOR_F {
        D2D1_COLOR_F {
            r: self.r,
            g: self.g,
            b: self.b,
            a: self.a,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TextAlign {
    Left,
    Center,
    Right,
}

pub struct D2dContext {
    pub d2d: ID2D1Factory,
    pub dwrite: IDWriteFactory,
    pub wic: IWICImagingFactory,
}

impl D2dContext {
    pub fn new() -> Result<Self, String> {
        unsafe {
            let d2d: ID2D1Factory =
                D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None)
                    .map_err(|e| format!("D2D1CreateFactory failed: {e}"))?;
            let dwrite: IDWriteFactory = DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED)
                .map_err(|e| format!("DWriteCreateFactory failed: {e}"))?;
            let wic: IWICImagingFactory =
                CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER)
                    .map_err(|e| format!("WICImagingFactory failed: {e}"))?;
            Ok(Self { d2d, dwrite, wic })
        }
    }

    pub fn make_text_format(
        &self,
        family: &str,
        size: f32,
        bold: bool,
        semibold: bool,
        align: TextAlign,
        v_center: bool,
        wrap: bool,
    ) -> Result<IDWriteTextFormat, String> {
        let wfam: Vec<u16> = family.encode_utf16().chain(std::iter::once(0)).collect();
        let weight = if bold {
            DWRITE_FONT_WEIGHT_BOLD
        } else if semibold {
            DWRITE_FONT_WEIGHT_SEMI_BOLD
        } else {
            DWRITE_FONT_WEIGHT_NORMAL
        };
        unsafe {
            let fmt = self
                .dwrite
                .CreateTextFormat(
                    PCWSTR(wfam.as_ptr()),
                    None,
                    weight,
                    DWRITE_FONT_STYLE_NORMAL,
                    DWRITE_FONT_STRETCH_NORMAL,
                    size.max(6.0),
                    w!("en-us"),
                )
                .map_err(|e| format!("CreateTextFormat failed: {e}"))?;
            let _ = fmt.SetTextAlignment(match align {
                TextAlign::Left => DWRITE_TEXT_ALIGNMENT_LEADING,
                TextAlign::Center => DWRITE_TEXT_ALIGNMENT_CENTER,
                TextAlign::Right => DWRITE_TEXT_ALIGNMENT_TRAILING,
            });
            let _ = fmt.SetParagraphAlignment(if v_center {
                DWRITE_PARAGRAPH_ALIGNMENT_CENTER
            } else {
                DWRITE_PARAGRAPH_ALIGNMENT_NEAR
            });
            let _ = fmt.SetWordWrapping(if wrap {
                DWRITE_WORD_WRAPPING_WRAP
            } else {
                DWRITE_WORD_WRAPPING_NO_WRAP
            });
            Ok(fmt)
        }
    }

    pub fn measure_text(&self, text: &str, fmt: &IDWriteTextFormat, max_w: f32, max_h: f32) -> (f32, f32) {
        let wide: Vec<u16> = text.encode_utf16().collect();
        unsafe {
            let Ok(layout): Result<IDWriteTextLayout, _> = self
                .dwrite
                .CreateTextLayout(&wide, fmt, max_w.max(1.0), max_h.max(1.0))
            else {
                return (0.0, 0.0);
            };
            let mut metrics = DWRITE_TEXT_METRICS::default();
            if layout.GetMetrics(&mut metrics).is_ok() {
                (metrics.widthIncludingTrailingWhitespace, metrics.height)
            } else {
                (0.0, 0.0)
            }
        }
    }
}

pub struct LayeredSurface {
    pub width: i32,
    pub height: i32,
    wic_bmp: IWICBitmap,
    pub rt: ID2D1RenderTarget,
    mem_dc: HDC,
    dib: HBITMAP,
    old_obj: HGDIOBJ,
    dib_bits: *mut u8,
    dib_byte_len: usize,
    /// Optional cached D2D bitmap for nearest-neighbor blitting of a dynamic sprite buffer.
    sprite_bmp: Option<(u32, u32, ID2D1Bitmap)>,
    /// Optional immutable background bitmap (uploaded once, e.g. frozen desktop in screenshot editor).
    static_bg: Option<(u32, u32, ID2D1Bitmap)>,
}

impl LayeredSurface {
    pub fn new(ctx: &D2dContext, width: i32, height: i32) -> Result<Self, String> {
        let w = width.max(1);
        let h = height.max(1);
        unsafe {
            let wic_bmp = ctx
                .wic
                .CreateBitmap(
                    w as u32,
                    h as u32,
                    &GUID_WICPixelFormat32bppPBGRA,
                    WICBitmapCacheOnDemand,
                )
                .map_err(|e| format!("WIC CreateBitmap failed: {e}"))?;

            let props = D2D1_RENDER_TARGET_PROPERTIES {
                r#type: D2D1_RENDER_TARGET_TYPE_SOFTWARE,
                pixelFormat: D2D1_PIXEL_FORMAT {
                    format: DXGI_FORMAT_B8G8R8A8_UNORM,
                    alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
                },
                dpiX: 96.0,
                dpiY: 96.0,
                ..Default::default()
            };
            let rt = ctx
                .d2d
                .CreateWicBitmapRenderTarget(&wic_bmp, &props)
                .map_err(|e| format!("CreateWicBitmapRenderTarget failed: {e}"))?;

            let mem_dc = CreateCompatibleDC(HDC::default());
            if mem_dc.is_invalid() {
                return Err("CreateCompatibleDC failed".into());
            }

            let bmi = BITMAPINFO {
                bmiHeader: BITMAPINFOHEADER {
                    biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                    biWidth: w,
                    biHeight: -h, // top-down PBGRA32 matching WIC
                    biPlanes: 1,
                    biBitCount: 32,
                    biCompression: BI_RGB.0,
                    ..Default::default()
                },
                ..Default::default()
            };
            let mut bits_ptr: *mut c_void = std::ptr::null_mut();
            let dib = CreateDIBSection(mem_dc, &bmi, DIB_RGB_COLORS, &mut bits_ptr, None, 0)
                .map_err(|e| {
                    let _ = DeleteDC(mem_dc);
                    format!("CreateDIBSection failed: {e}")
                })?;
            let old_obj = SelectObject(mem_dc, dib);

            Ok(Self {
                width: w,
                height: h,
                wic_bmp,
                rt,
                mem_dc,
                dib,
                old_obj,
                dib_bits: bits_ptr as *mut u8,
                dib_byte_len: (w as usize) * (h as usize) * 4,
                sprite_bmp: None,
                static_bg: None,
            })
        }
    }

    pub fn resize_if_needed(&mut self, ctx: &D2dContext, width: i32, height: i32) -> Result<(), String> {
        let w = width.max(1);
        let h = height.max(1);
        if self.width == w && self.height == h {
            return Ok(());
        }
        *self = Self::new(ctx, w, h)?;
        Ok(())
    }

    pub fn begin_draw(&self) {
        unsafe {
            self.rt.BeginDraw();
            self.rt.Clear(Some(&D2D1_COLOR_F {
                r: 0.0,
                g: 0.0,
                b: 0.0,
                a: 0.0,
            }));
        }
    }

    pub fn begin_draw_no_clear(&self) {
        unsafe {
            self.rt.BeginDraw();
        }
    }

    /// Uploads an immutable PBGRA32 image once into a cached D2D bitmap (0 copy per frame thereafter).
    pub fn upload_static_bg(&mut self, src_w: u32, src_h: u32, pbgra: &[u8]) {
        if src_w == 0 || src_h == 0 || pbgra.len() < (src_w as usize * src_h as usize * 4) {
            return;
        }
        unsafe {
            let props = D2D1_BITMAP_PROPERTIES {
                pixelFormat: D2D1_PIXEL_FORMAT {
                    format: DXGI_FORMAT_B8G8R8A8_UNORM,
                    alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
                },
                dpiX: 96.0,
                dpiY: 96.0,
            };
            if let Ok(bmp) = self.rt.CreateBitmap(
                windows::Win32::Graphics::Direct2D::Common::D2D_SIZE_U {
                    width: src_w,
                    height: src_h,
                },
                Some(pbgra.as_ptr() as *const _),
                src_w * 4,
                &props,
            ) {
                self.static_bg = Some((src_w, src_h, bmp));
            }
        }
    }

    /// Blits only the sub-rectangle `(x, y, w, h)` of the cached static background (1:1 pixels).
    pub fn draw_static_bg_rect(&self, x: f32, y: f32, w: f32, h: f32) {
        if w <= 0.0 || h <= 0.0 {
            return;
        }
        if let Some((_, _, ref bmp)) = self.static_bg {
            let rc = D2D_RECT_F {
                left: x,
                top: y,
                right: x + w,
                bottom: y + h,
            };
            unsafe {
                self.rt.DrawBitmap(
                    bmp,
                    Some(&rc),
                    1.0,
                    D2D1_BITMAP_INTERPOLATION_MODE_NEAREST_NEIGHBOR,
                    Some(&rc),
                );
            }
        }
    }

    pub fn fill_rect(&self, x: f32, y: f32, w: f32, h: f32, col: ColorF) {
        if w <= 0.0 || h <= 0.0 || col.a <= 0.0 {
            return;
        }
        unsafe {
            if let Ok(brush) = self.rt.CreateSolidColorBrush(&col.to_d2d(), None) {
                let rect = D2D_RECT_F {
                    left: x,
                    top: y,
                    right: x + w,
                    bottom: y + h,
                };
                self.rt.FillRectangle(&rect, &brush);
            }
        }
    }

    pub fn stroke_rect(&self, x: f32, y: f32, w: f32, h: f32, stroke: f32, col: ColorF) {
        if w <= 0.0 || h <= 0.0 || col.a <= 0.0 {
            return;
        }
        unsafe {
            if let Ok(brush) = self.rt.CreateSolidColorBrush(&col.to_d2d(), None) {
                let half = stroke * 0.5;
                let rect = D2D_RECT_F {
                    left: x + half,
                    top: y + half,
                    right: x + w - half,
                    bottom: y + h - half,
                };
                self.rt.DrawRectangle(&rect, &brush, stroke, None);
            }
        }
    }

    pub fn fill_rounded_rect(&self, x: f32, y: f32, w: f32, h: f32, r: f32, col: ColorF) {
        if w <= 0.0 || h <= 0.0 || col.a <= 0.0 {
            return;
        }
        unsafe {
            if let Ok(brush) = self.rt.CreateSolidColorBrush(&col.to_d2d(), None) {
                let rr = D2D1_ROUNDED_RECT {
                    rect: D2D_RECT_F {
                        left: x,
                        top: y,
                        right: x + w,
                        bottom: y + h,
                    },
                    radiusX: r,
                    radiusY: r,
                };
                self.rt.FillRoundedRectangle(&rr, &brush);
            }
        }
    }

    pub fn stroke_rounded_rect(&self, x: f32, y: f32, w: f32, h: f32, r: f32, stroke: f32, col: ColorF) {
        if w <= 0.0 || h <= 0.0 || col.a <= 0.0 {
            return;
        }
        unsafe {
            if let Ok(brush) = self.rt.CreateSolidColorBrush(&col.to_d2d(), None) {
                let half = stroke * 0.5;
                let rr = D2D1_ROUNDED_RECT {
                    rect: D2D_RECT_F {
                        left: x + half,
                        top: y + half,
                        right: x + w - half,
                        bottom: y + h - half,
                    },
                    radiusX: r,
                    radiusY: r,
                };
                self.rt.DrawRoundedRectangle(&rr, &brush, stroke, None);
            }
        }
    }

    pub fn draw_line(&self, x0: f32, y0: f32, x1: f32, y1: f32, width: f32, col: ColorF) {
        unsafe {
            if let Ok(brush) = self.rt.CreateSolidColorBrush(&col.to_d2d(), None) {
                self.rt.DrawLine(
                    D2D_POINT_2F { x: x0, y: y0 },
                    D2D_POINT_2F { x: x1, y: y1 },
                    &brush,
                    width,
                    None,
                );
            }
        }
    }

    pub fn draw_line_round(&self, ctx: &D2dContext, x0: f32, y0: f32, x1: f32, y1: f32, width: f32, col: ColorF) {
        unsafe {
            let props = D2D1_STROKE_STYLE_PROPERTIES {
                startCap: D2D1_CAP_STYLE_ROUND,
                endCap: D2D1_CAP_STYLE_ROUND,
                lineJoin: D2D1_LINE_JOIN_ROUND,
                ..Default::default()
            };
            let style = ctx.d2d.CreateStrokeStyle(&props, None).ok();
            if let Ok(brush) = self.rt.CreateSolidColorBrush(&col.to_d2d(), None) {
                self.rt.DrawLine(
                    D2D_POINT_2F { x: x0, y: y0 },
                    D2D_POINT_2F { x: x1, y: y1 },
                    &brush,
                    width,
                    style.as_ref(),
                );
            }
        }
    }

    pub fn draw_dashed_rect(&self, ctx: &D2dContext, x: f32, y: f32, w: f32, h: f32, stroke: f32, dash: f32, gap: f32, col: ColorF) {
        if w <= 0.0 || h <= 0.0 {
            return;
        }
        unsafe {
            let props = D2D1_STROKE_STYLE_PROPERTIES {
                dashStyle: D2D1_DASH_STYLE_CUSTOM,
                ..Default::default()
            };
            let dashes = [dash / stroke.max(1.0), gap / stroke.max(1.0)];
            let style = ctx.d2d.CreateStrokeStyle(&props, Some(&dashes)).ok();
            if let Ok(brush) = self.rt.CreateSolidColorBrush(&col.to_d2d(), None) {
                let half = stroke * 0.5;
                let rect = D2D_RECT_F {
                    left: x + half,
                    top: y + half,
                    right: x + w - half,
                    bottom: y + h - half,
                };
                self.rt.DrawRectangle(&rect, &brush, stroke, style.as_ref());
            }
        }
    }

    pub fn fill_triangle(&self, ctx: &D2dContext, p0: (f32, f32), p1: (f32, f32), p2: (f32, f32), col: ColorF) {
        unsafe {
            let Ok(geo) = ctx.d2d.CreatePathGeometry() else { return; };
            let Ok(sink) = geo.Open() else { return; };
            sink.BeginFigure(D2D_POINT_2F { x: p0.0, y: p0.1 }, D2D1_FIGURE_BEGIN_FILLED);
            sink.AddLine(D2D_POINT_2F { x: p1.0, y: p1.1 });
            sink.AddLine(D2D_POINT_2F { x: p2.0, y: p2.1 });
            sink.EndFigure(D2D1_FIGURE_END_CLOSED);
            let _ = sink.Close();
            if let Ok(brush) = self.rt.CreateSolidColorBrush(&col.to_d2d(), None) {
                self.rt.FillGeometry(&geo, &brush, None);
            }
        }
    }

    pub fn fill_circle(&self, cx: f32, cy: f32, r: f32, col: ColorF) {
        if r <= 0.0 || col.a <= 0.0 {
            return;
        }
        unsafe {
            if let Ok(brush) = self.rt.CreateSolidColorBrush(&col.to_d2d(), None) {
                let ell = D2D1_ELLIPSE {
                    point: D2D_POINT_2F { x: cx, y: cy },
                    radiusX: r,
                    radiusY: r,
                };
                self.rt.FillEllipse(&ell, &brush);
            }
        }
    }

    pub fn stroke_circle(&self, cx: f32, cy: f32, r: f32, stroke: f32, col: ColorF) {
        if r <= 0.0 || stroke <= 0.0 || col.a <= 0.0 {
            return;
        }
        unsafe {
            if let Ok(brush) = self.rt.CreateSolidColorBrush(&col.to_d2d(), None) {
                let ell = D2D1_ELLIPSE {
                    point: D2D_POINT_2F { x: cx, y: cy },
                    radiusX: r,
                    radiusY: r,
                };
                self.rt.DrawEllipse(&ell, &brush, stroke, None);
            }
        }
    }

    pub fn draw_polyline_round(&self, ctx: &D2dContext, pts: &[(f32, f32)], ox: f32, oy: f32, width: f32, col: ColorF) {
        if pts.is_empty() {
            return;
        }
        if pts.len() == 1 {
            self.fill_circle(pts[0].0 - ox, pts[0].1 - oy, width * 0.5, col);
            return;
        }
        unsafe {
            let Ok(geo) = ctx.d2d.CreatePathGeometry() else { return; };
            let Ok(sink) = geo.Open() else { return; };
            sink.BeginFigure(
                D2D_POINT_2F { x: pts[0].0 - ox, y: pts[0].1 - oy },
                D2D1_FIGURE_BEGIN_HOLLOW,
            );
            for &(px, py) in &pts[1..] {
                sink.AddLine(D2D_POINT_2F { x: px - ox, y: py - oy });
            }
            sink.EndFigure(D2D1_FIGURE_END_OPEN);
            let _ = sink.Close();
            let props = D2D1_STROKE_STYLE_PROPERTIES {
                startCap: D2D1_CAP_STYLE_ROUND,
                endCap: D2D1_CAP_STYLE_ROUND,
                lineJoin: D2D1_LINE_JOIN_ROUND,
                ..Default::default()
            };
            let style = ctx.d2d.CreateStrokeStyle(&props, None).ok();
            if let Ok(brush) = self.rt.CreateSolidColorBrush(&col.to_d2d(), None) {
                self.rt.DrawGeometry(&geo, &brush, width, style.as_ref());
            }
        }
    }

    pub fn draw_text(&self, text: &str, fmt: &IDWriteTextFormat, x: f32, y: f32, w: f32, h: f32, col: ColorF) {
        if text.is_empty() || w <= 0.0 || h <= 0.0 {
            return;
        }
        let wide: Vec<u16> = text.encode_utf16().collect();
        unsafe {
            if let Ok(brush) = self.rt.CreateSolidColorBrush(&col.to_d2d(), None) {
                let rect = D2D_RECT_F {
                    left: x,
                    top: y,
                    right: x + w,
                    bottom: y + h,
                };
                self.rt.DrawText(
                    &wide,
                    fmt,
                    &rect,
                    &brush,
                    D2D1_DRAW_TEXT_OPTIONS_ENABLE_COLOR_FONT | D2D1_DRAW_TEXT_OPTIONS_CLIP,
                    windows::Win32::Graphics::DirectWrite::DWRITE_MEASURING_MODE_NATURAL,
                );
            }
        }
    }

    pub fn push_clip(&self, x: f32, y: f32, w: f32, h: f32) {
        unsafe {
            let rect = D2D_RECT_F {
                left: x,
                top: y,
                right: x + w.max(0.0),
                bottom: y + h.max(0.0),
            };
            self.rt.PushAxisAlignedClip(&rect, D2D1_ANTIALIAS_MODE_ALIASED);
        }
    }

    pub fn pop_clip(&self) {
        unsafe {
            self.rt.PopAxisAlignedClip();
        }
    }

    /// Crisp 9x9 pixel-art close (×) icon matching index.html SVG 1-to-1.
    pub fn draw_pixel_close_icon(&self, bx: f32, by: f32, bw: f32, bh: f32, icon_px: f32, col: ColorF) {
        let u = (icon_px / 9.0).max(1.0);
        let ox = bx + ((bw - u * 9.0) * 0.5).floor();
        let oy = by + ((bh - u * 9.0) * 0.5).floor();
        let rects = [
            (1.0, 1.0, 2.0, 2.0),
            (6.0, 1.0, 2.0, 2.0),
            (3.0, 3.0, 3.0, 3.0),
            (1.0, 6.0, 2.0, 2.0),
            (6.0, 6.0, 2.0, 2.0),
        ];
        for (rx, ry, rw, rh) in rects {
            self.fill_rect(ox + rx * u, oy + ry * u, rw * u, rh * u, col);
        }
    }

    /// Crisp 10x10 pixel-art copy icon matching index.html SVG 1-to-1.
    pub fn draw_pixel_copy_icon(&self, bx: f32, by: f32, bw: f32, bh: f32, icon_px: f32, col: ColorF) {
        let u = (icon_px / 10.0).max(1.0);
        let ox = bx + ((bw - u * 10.0) * 0.5).floor();
        let oy = by + ((bh - u * 10.0) * 0.5).floor();
        let rects = [
            (3.0, 1.0, 6.0, 1.0),
            (3.0, 1.0, 1.0, 2.0),
            (8.0, 1.0, 1.0, 6.0),
            (7.0, 6.0, 2.0, 1.0),
            (1.0, 3.0, 6.0, 1.0),
            (1.0, 3.0, 1.0, 6.0),
            (6.0, 3.0, 1.0, 6.0),
            (1.0, 8.0, 6.0, 1.0),
        ];
        for (rx, ry, rw, rh) in rects {
            self.fill_rect(ox + rx * u, oy + ry * u, rw * u, rh * u, col);
        }
    }

    /// Crisp 10x10 pixel-art check icon matching companion.ts BUBBLE_ICON_CHECK.
    pub fn draw_pixel_check_icon(&self, bx: f32, by: f32, bw: f32, bh: f32, icon_px: f32, col: ColorF) {
        let u = (icon_px / 10.0).max(1.0);
        let ox = bx + ((bw - u * 10.0) * 0.5).floor();
        let oy = by + ((bh - u * 10.0) * 0.5).floor();
        let rects = [
            (1.0, 5.0, 2.0, 2.0),
            (3.0, 7.0, 2.0, 2.0),
            (5.0, 5.0, 2.0, 2.0),
            (7.0, 3.0, 2.0, 2.0),
        ];
        for (rx, ry, rw, rh) in rects {
            self.fill_rect(ox + rx * u, oy + ry * u, rw * u, rh * u, col);
        }
    }

    /// Crisp 10x10 pixel-art music note icon matching index.html .mp-note.
    pub fn draw_pixel_note_icon(&self, x: f32, y: f32, icon_px: f32, col: ColorF) {
        let u = (icon_px / 10.0).max(1.0);
        let rects = [
            (4.0, 1.0, 5.0, 2.0),
            (4.0, 3.0, 1.0, 5.0),
            (8.0, 3.0, 1.0, 4.0),
            (2.0, 7.0, 3.0, 2.0),
            (6.0, 6.0, 3.0, 2.0),
        ];
        for (rx, ry, rw, rh) in rects {
            self.fill_rect(x + rx * u, y + ry * u, rw * u, rh * u, col);
        }
    }

    /// Crisp 12x12 pixel-art mini-player icons matching index.html & companion.ts 1-to-1.
    pub fn draw_pixel_media_icon(&self, kind: &str, bx: f32, by: f32, bw: f32, bh: f32, icon_px: f32, col: ColorF) {
        let u = (icon_px / 12.0).max(1.0);
        let ox = bx + ((bw - u * 12.0) * 0.5).floor();
        let oy = by + ((bh - u * 12.0) * 0.5).floor();
        let rects: &[(f32, f32, f32, f32)] = match kind {
            "prev" => &[
                (1.0, 2.0, 2.0, 8.0),
                (4.0, 5.0, 1.0, 2.0),
                (5.0, 4.0, 1.0, 4.0),
                (6.0, 3.0, 2.0, 6.0),
                (8.0, 2.0, 2.0, 8.0),
            ],
            "next" => &[
                (2.0, 2.0, 2.0, 8.0),
                (4.0, 3.0, 2.0, 6.0),
                (6.0, 4.0, 1.0, 4.0),
                (7.0, 5.0, 1.0, 2.0),
                (9.0, 2.0, 2.0, 8.0),
            ],
            "pause" => &[
                (2.0, 2.0, 3.0, 8.0),
                (7.0, 2.0, 3.0, 8.0),
            ],
            _ => &[
                (3.0, 2.0, 2.0, 8.0),
                (5.0, 3.0, 2.0, 6.0),
                (7.0, 4.0, 2.0, 4.0),
                (9.0, 5.0, 1.0, 2.0),
            ],
        };
        for &(rx, ry, rw, rh) in rects {
            self.fill_rect(ox + rx * u, oy + ry * u, rw * u, rh * u, col);
        }
    }

    /// Draws an authentic Pixel Pal crisp pixel-art card matching companion.css 1-to-1:
    /// 4px hard shadow + 2px outer dark outline (#070b13) + fill (#101624) + 2px bright border (#38bdf8)
    /// + 2px top inner highlight + exact 10x10 CSS 45-deg diamond tail.
    pub fn draw_pixel_card(
        &self,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        bg: ColorF,
        border: ColorF,
        shadow: ColorF,
        tail_x: Option<f32>,
        tail_top: bool,
        dpi: f32,
    ) {
        let d = dpi.max(1.0);
        let b2 = (2.0 * d).round();
        let sh = (4.0 * d).round();
        let outer = ColorF::rgb(7, 11, 19);

        // 4px hard pixel drop shadow
        self.fill_rect(x + sh, y + sh, w, h, shadow);
        // 2px outer black pixel outline (box-shadow: 0 0 0 2px #070b13)
        self.fill_rect(x - b2, y - b2, w + b2 * 2.0, h + b2 * 2.0, outer);
        // Main body fill
        self.fill_rect(x, y, w, h, bg);
        // Subtle 2px top inner highlight (inset 0 2px 0 rgba(255,255,255,0.08))
        self.fill_rect(x + b2, y + b2, (w - b2 * 2.0).max(0.0), b2, ColorF::rgba(255, 255, 255, 20));
        // Crisp 2px bright border
        self.stroke_rect(x, y, w, h, b2, border);

        // Exact CSS ::after 10x10px rotated 45° diamond tail (matches companion.css pixel-for-pixel!)
        if let Some(tx) = tail_x {
            let cx = tx.clamp(x + w * 0.14, x + w * 0.86).round();
            let sz = (10.0 * d).round();
            let half = sz * 0.5;
            // CSS: bottom: -7px with height: 10px => center of diamond sits right on card bottom edge (y + h - 2px + 2px = y + h)
            let cy = if tail_top { (y + b2 * 0.5).round() } else { (y + h - b2 * 0.5).round() };
            let c45 = std::f32::consts::FRAC_1_SQRT_2;
            let s45 = std::f32::consts::FRAC_1_SQRT_2;
            let rot = Matrix3x2 {
                M11: c45,
                M12: s45,
                M21: -s45,
                M22: c45,
                M31: cx,
                M32: cy,
            };
            unsafe {
                self.rt.SetTransform(&rot);
                // Fill rotated 10x10 square with card bg (cleanly bridges the 2px card border!)
                self.fill_rect(-half, -half, sz, sz, bg);
                // Draw only the two outer border edges of the rotated square (exact CSS border-right & border-bottom)
                if tail_top {
                    // border-left + border-top
                    self.fill_rect(-half, -half, b2, sz, border);
                    self.fill_rect(-half, -half, sz, b2, border);
                } else {
                    // border-right + border-bottom
                    self.fill_rect(half - b2, -half, b2, sz, border);
                    self.fill_rect(-half, half - b2, sz, b2, border);
                }
                self.rt.SetTransform(&Matrix3x2::identity());
            }
        }
    }

    /// Uploads a PBGRA32 buffer (e.g. 180x158 pet stage) and draws it with crisp nearest-neighbor scaling.
    pub fn draw_pbgra_nearest(
        &mut self,
        src_w: u32,
        src_h: u32,
        pbgra: &[u8],
        dst_x: f32,
        dst_y: f32,
        dst_w: f32,
        dst_h: f32,
        opacity: f32,
    ) {
        if src_w == 0 || src_h == 0 || pbgra.len() < (src_w as usize * src_h as usize * 4) {
            return;
        }
        unsafe {
            let need_create = match &self.sprite_bmp {
                Some((bw, bh, _)) => *bw != src_w || *bh != src_h,
                None => true,
            };
            if need_create {
                let props = D2D1_BITMAP_PROPERTIES {
                    pixelFormat: D2D1_PIXEL_FORMAT {
                        format: DXGI_FORMAT_B8G8R8A8_UNORM,
                        alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
                    },
                    dpiX: 96.0,
                    dpiY: 96.0,
                };
                if let Ok(bmp) = self.rt.CreateBitmap(
                    windows::Win32::Graphics::Direct2D::Common::D2D_SIZE_U {
                        width: src_w,
                        height: src_h,
                    },
                    Some(pbgra.as_ptr() as *const _),
                    src_w * 4,
                    &props,
                ) {
                    self.sprite_bmp = Some((src_w, src_h, bmp));
                }
            } else if let Some((_, _, ref bmp)) = self.sprite_bmp {
                let _ = bmp.CopyFromMemory(None, pbgra.as_ptr() as *const _, src_w * 4);
            }

            if let Some((_, _, ref bmp)) = self.sprite_bmp {
                let dest = D2D_RECT_F {
                    left: dst_x,
                    top: dst_y,
                    right: dst_x + dst_w,
                    bottom: dst_y + dst_h,
                };
                self.rt.DrawBitmap(
                    bmp,
                    Some(&dest),
                    opacity.clamp(0.0, 1.0),
                    D2D1_BITMAP_INTERPOLATION_MODE_NEAREST_NEIGHBOR,
                    None,
                );
            }
        }
    }

    /// Uploads a temporary PBGRA32 buffer (e.g. Gaussian drop-shadow glow) and draws it with smooth linear filtering.
    pub fn draw_pbgra_linear(
        &self,
        src_w: u32,
        src_h: u32,
        pbgra: &[u8],
        dst_x: f32,
        dst_y: f32,
        dst_w: f32,
        dst_h: f32,
        opacity: f32,
    ) {
        if src_w == 0 || src_h == 0 || pbgra.len() < (src_w as usize * src_h as usize * 4) {
            return;
        }
        unsafe {
            let props = D2D1_BITMAP_PROPERTIES {
                pixelFormat: D2D1_PIXEL_FORMAT {
                    format: DXGI_FORMAT_B8G8R8A8_UNORM,
                    alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
                },
                dpiX: 96.0,
                dpiY: 96.0,
            };
            if let Ok(bmp) = self.rt.CreateBitmap(
                windows::Win32::Graphics::Direct2D::Common::D2D_SIZE_U {
                    width: src_w,
                    height: src_h,
                },
                Some(pbgra.as_ptr() as *const _),
                src_w * 4,
                &props,
            ) {
                let dest = D2D_RECT_F {
                    left: dst_x,
                    top: dst_y,
                    right: dst_x + dst_w,
                    bottom: dst_y + dst_h,
                };
                self.rt.DrawBitmap(
                    &bmp,
                    Some(&dest),
                    opacity.clamp(0.0, 1.0),
                    D2D1_BITMAP_INTERPOLATION_MODE_LINEAR,
                    None,
                );
            }
        }
    }

    /// Finishes drawing and copies the WIC bitmap into the GDI DIBSection.
    pub fn end_draw_to_dib(&self) -> Result<(), String> {
        unsafe {
            self.rt
                .EndDraw(None, None)
                .map_err(|e| format!("D2D EndDraw failed: {e}"))?;
            let rc = WICRect {
                X: 0,
                Y: 0,
                Width: self.width,
                Height: self.height,
            };
            let slice = std::slice::from_raw_parts_mut(self.dib_bits, self.dib_byte_len);
            self.wic_bmp
                .CopyPixels(&rc, (self.width * 4) as u32, slice)
                .map_err(|e| format!("WIC CopyPixels failed: {e}"))?;
            Ok(())
        }
    }

    /// Presents the finished surface to a WS_EX_LAYERED window with per-pixel alpha!
    /// Windows automatically makes every pixel with alpha == 0 completely click-through!
    pub fn present_layered(&self, hwnd: HWND, win_x: i32, win_y: i32, global_alpha: u8) -> Result<(), String> {
        self.end_draw_to_dib()?;
        unsafe {
            let pt_dst = POINT { x: win_x, y: win_y };
            let size = SIZE {
                cx: self.width,
                cy: self.height,
            };
            let pt_src = POINT { x: 0, y: 0 };
            let blend = BLENDFUNCTION {
                BlendOp: AC_SRC_OVER as u8,
                BlendFlags: 0,
                SourceConstantAlpha: global_alpha,
                AlphaFormat: AC_SRC_ALPHA as u8,
            };
            UpdateLayeredWindow(
                hwnd,
                HDC::default(),
                Some(&pt_dst),
                Some(&size),
                self.mem_dc,
                Some(&pt_src),
                windows::Win32::Foundation::COLORREF(0),
                Some(&blend),
                ULW_ALPHA,
            )
            .map_err(|e| format!("UpdateLayeredWindow failed: {e}"))
        }
    }

    /// Finishes drawing and copies ONLY the dirty rectangle `(rx, ry, rw, rh)` from WIC into the GDI DIBSection.
    pub fn end_draw_to_dib_rect(&self, rx: i32, ry: i32, rw: i32, rh: i32) -> Result<(), String> {
        unsafe {
            self.rt
                .EndDraw(None, None)
                .map_err(|e| format!("D2D EndDraw failed: {e}"))?;
            let x0 = rx.clamp(0, self.width);
            let y0 = ry.clamp(0, self.height);
            let x1 = (rx + rw).clamp(x0, self.width);
            let y1 = (ry + rh).clamp(y0, self.height);
            let cw = x1 - x0;
            let ch = y1 - y0;
            if cw <= 0 || ch <= 0 {
                return Ok(());
            }
            let rc = WICRect {
                X: x0,
                Y: y0,
                Width: cw,
                Height: ch,
            };
            let stride = (self.width * 4) as u32;
            let start_off = ((y0 as usize) * (self.width as usize) + (x0 as usize)) * 4;
            let remaining = self.dib_byte_len.saturating_sub(start_off);
            let slice = std::slice::from_raw_parts_mut(self.dib_bits.add(start_off), remaining);
            self.wic_bmp
                .CopyPixels(&rc, stride, slice)
                .map_err(|e| format!("WIC CopyPixels(rect) failed: {e}"))?;
            Ok(())
        }
    }

    /// Copies the DIB to a normal window DC (used for Screenshot Editor WM_PAINT).
    pub fn blit_to_dc(&self, hdc: HDC) {
        unsafe {
            let _ = BitBlt(hdc, 0, 0, self.width, self.height, self.mem_dc, 0, 0, SRCCOPY);
        }
    }

    /// Copies only the invalidated sub-rectangle of the DIB to a normal window DC.
    pub fn blit_rect_to_dc(&self, hdc: HDC, x: i32, y: i32, w: i32, h: i32) {
        if w <= 0 || h <= 0 {
            return;
        }
        unsafe {
            let _ = BitBlt(hdc, x, y, w, h, self.mem_dc, x, y, SRCCOPY);
        }
    }

    /// Alpha-blends this premultiplied BGRA surface onto a target DC at `(dst_x, dst_y)` (for cached toolbars/popups).
    pub fn alpha_blend_to_dc(&self, hdc: HDC, dst_x: i32, dst_y: i32) {
        unsafe {
            let bf = BLENDFUNCTION {
                BlendOp: AC_SRC_OVER as u8,
                BlendFlags: 0,
                SourceConstantAlpha: 255,
                AlphaFormat: AC_SRC_ALPHA as u8,
            };
            let _ = GdiAlphaBlend(
                hdc,
                dst_x,
                dst_y,
                self.width,
                self.height,
                self.mem_dc,
                0,
                0,
                self.width,
                self.height,
                bf,
            );
        }
    }

    /// Returns a fresh top-down BGRA32 byte copy of the DIB pixels.
    pub fn copy_bgra_bytes(&self) -> Vec<u8> {
        unsafe { std::slice::from_raw_parts(self.dib_bits, self.dib_byte_len).to_vec() }
    }
}

impl Drop for LayeredSurface {
    fn drop(&mut self) {
        unsafe {
            if !self.mem_dc.is_invalid() {
                let _ = SelectObject(self.mem_dc, self.old_obj);
                let _ = DeleteObject(self.dib);
                let _ = DeleteDC(self.mem_dc);
            }
        }
    }
}
