//! Pure-Rust Direct2D Software WIC Renderer + DirectWrite + UpdateLayeredWindow blitter.
//! Zero GPU / VRAM usage in idle, native Windows typography + color emoji, crisp nearest-neighbor pixel art.

use std::ffi::c_void;
use windows::core::{PCWSTR, w};
use windows::Win32::Foundation::{HWND, POINT, SIZE};
use windows::Win32::Graphics::Direct2D::Common::{
    D2D1_ALPHA_MODE_PREMULTIPLIED, D2D1_COLOR_F, D2D1_PIXEL_FORMAT, D2D_POINT_2F, D2D_RECT_F,
};
use windows::Win32::Graphics::Direct2D::{
    D2D1CreateFactory, ID2D1Bitmap, ID2D1Factory, ID2D1RenderTarget, D2D1_BITMAP_INTERPOLATION_MODE_NEAREST_NEIGHBOR,
    D2D1_BITMAP_PROPERTIES, D2D1_DRAW_TEXT_OPTIONS_CLIP, D2D1_DRAW_TEXT_OPTIONS_ENABLE_COLOR_FONT,
    D2D1_FACTORY_TYPE_SINGLE_THREADED, D2D1_RENDER_TARGET_PROPERTIES,
    D2D1_RENDER_TARGET_TYPE_SOFTWARE, D2D1_ROUNDED_RECT,
};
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
    BitBlt, CreateCompatibleDC, CreateDIBSection, DeleteDC, DeleteObject, SelectObject, AC_SRC_ALPHA,
    AC_SRC_OVER, BITMAPINFO, BITMAPINFOHEADER, BI_RGB, BLENDFUNCTION, DIB_RGB_COLORS, HBITMAP, HDC,
    HGDIOBJ, SRCCOPY,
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

    /// Draws an authentic Pixel Pal crisp pixel-art card matching companion.css:
    /// 4px hard shadow + 2px outer dark outline (#070b13) + fill (#101624) + 2px bright border (#38bdf8)
    /// + 2px top inner highlight + stepped pixel tail.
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
    ) {
        let outer = ColorF::rgb(7, 11, 19);
        // 4px hard pixel drop shadow
        self.fill_rect(x + 4.0, y + 4.0, w, h, shadow);
        // 2px outer black pixel outline (box-shadow: 0 0 0 2px #070b13)
        self.fill_rect(x - 2.0, y - 2.0, w + 4.0, h + 4.0, outer);
        // Main body fill
        self.fill_rect(x, y, w, h, bg);
        // Subtle 2px top inner highlight (inset 0 2px 0 rgba(255,255,255,0.08))
        self.fill_rect(x + 2.0, y + 2.0, (w - 4.0).max(0.0), 2.0, ColorF::rgba(255, 255, 255, 22));
        // Crisp 2px bright border
        self.stroke_rect(x, y, w, h, 2.0, border);
        // Stepped pixel tail pointing toward pet
        if let Some(tx) = tail_x {
            let cx = tx.clamp(x + 14.0, x + w - 14.0).round();
            if tail_top {
                self.fill_rect(cx - 7.0, y - 4.0, 14.0, 4.0, outer);
                self.fill_rect(cx - 5.0, y - 6.0, 10.0, 2.0, outer);
                self.fill_rect(cx - 3.0, y - 8.0, 6.0, 2.0, outer);

                self.fill_rect(cx - 5.0, y - 2.0, 10.0, 4.0, bg);
                self.fill_rect(cx - 5.0, y - 2.0, 2.0, 2.0, border);
                self.fill_rect(cx + 3.0, y - 2.0, 2.0, 2.0, border);
                self.fill_rect(cx - 3.0, y - 4.0, 6.0, 2.0, bg);
                self.fill_rect(cx - 3.0, y - 4.0, 2.0, 2.0, border);
                self.fill_rect(cx + 1.0, y - 4.0, 2.0, 2.0, border);
                self.fill_rect(cx - 1.0, y - 6.0, 2.0, 2.0, border);
            } else {
                self.fill_rect(cx - 7.0, y + h, 14.0, 4.0, outer);
                self.fill_rect(cx - 5.0, y + h + 4.0, 10.0, 2.0, outer);
                self.fill_rect(cx - 3.0, y + h + 6.0, 6.0, 2.0, outer);

                self.fill_rect(cx - 5.0, y + h - 2.0, 10.0, 4.0, bg);
                self.fill_rect(cx - 5.0, y + h, 2.0, 2.0, border);
                self.fill_rect(cx + 3.0, y + h, 2.0, 2.0, border);
                self.fill_rect(cx - 3.0, y + h + 2.0, 6.0, 2.0, bg);
                self.fill_rect(cx - 3.0, y + h + 2.0, 2.0, 2.0, border);
                self.fill_rect(cx + 1.0, y + h + 2.0, 2.0, 2.0, border);
                self.fill_rect(cx - 1.0, y + h + 4.0, 2.0, 2.0, border);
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

    /// Copies the DIB to a normal window DC (used for Screenshot Editor WM_PAINT).
    pub fn blit_to_dc(&self, hdc: HDC) {
        unsafe {
            let _ = BitBlt(hdc, 0, 0, self.width, self.height, self.mem_dc, 0, 0, SRCCOPY);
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
