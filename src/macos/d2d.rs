use std::cell::Cell;
use std::ffi::c_void;
use std::rc::Rc;
include!("../draw_types.rs");
include!("../pixel_widgets.rs");

type Canvas = *mut c_void;
extern "C" {
    fn pal_canvas(w: i32, h: i32) -> Canvas;
    fn pal_canvas_scaled(w: i32, h: i32, scale: i32) -> Canvas;
    fn pal_free(canvas: Canvas);
    fn pal_bytes(canvas: Canvas) -> *const u8;
    fn pal_shape(
        canvas: Canvas,
        kind: i32,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        r: f32,
        line: f32,
        color: u32,
    );
    fn pal_bitmap(
        canvas: Canvas,
        ptr: *const u8,
        sw: u32,
        sh: u32,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        a: f32,
        linear: bool,
    );
    fn pal_text(
        canvas: Canvas,
        ptr: *const u8,
        len: usize,
        fmt: &Format,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        color: u32,
        size: *mut f32,
    );
    fn pal_present(
        canvas: Canvas,
        id: i32,
        x: i32,
        y: i32,
        w: i32,
        h: i32,
        alpha: f32,
        interactive: bool,
    );
}
impl ColorF {
    fn packed(self) -> u32 {
        u32::from_be_bytes([self.r, self.g, self.b, self.a].map(|v| (v * 255.).round() as u8))
    }
}
#[repr(C)]
pub struct Format {
    size: f32,
    weight: i32,
    align: i32,
    center: bool,
    wrap: bool,
    mono: bool,
}
pub struct D2dContext {
    draw_count: Rc<Cell<u32>>,
}
impl D2dContext {
    pub fn new() -> Result<Self, String> {
        Ok(Self {
            draw_count: Rc::new(Cell::new(0)),
        })
    }
    pub fn draw_count(&self) -> u32 {
        self.draw_count.get()
    }
    pub fn reset_draw_count(&self) {
        self.draw_count.set(0);
    }
    pub fn has_live_factory(&self) -> bool {
        false
    }
    pub fn release_d2d_factory(&self) {}
    pub fn make_text_format(
        &self,
        family: &str,
        size: f32,
        bold: bool,
        semibold: bool,
        align: TextAlign,
        center: bool,
        wrap: bool,
    ) -> Result<Format, String> {
        Ok(Format {
            size,
            weight: if bold { 2 } else { semibold as i32 },
            align: align as i32,
            center,
            wrap,
            mono: family.contains("Consolas"),
        })
    }
    pub fn measure_text(&self, t: &str, f: &Format, w: f32, h: f32) -> (f32, f32) {
        let mut size = [0.; 2];
        unsafe {
            pal_text(
                std::ptr::null_mut(),
                t.as_ptr(),
                t.len(),
                f,
                0.,
                0.,
                w,
                h,
                0,
                size.as_mut_ptr(),
            )
        };
        (size[0], size[1])
    }
}
/// Premultiplied Porter-Duff `DstOver`: composites `src` UNDERNEATH existing `dst` pixels.
#[inline(always)]
fn blend_pbgra_under_px(dst: &mut [u8], mut sb: u32, mut sg: u32, mut sr: u32, mut sa: u32, op: u32) {
    let da = dst[3] as u32;
    if sa == 0 || da == 255 {
        return;
    }
    if op < 255 {
        sb = (sb * op + 127) / 255;
        sg = (sg * op + 127) / 255;
        sr = (sr * op + 127) / 255;
        sa = (sa * op + 127) / 255;
        if sa == 0 {
            return;
        }
    }
    if da == 0 {
        dst[0] = sb.min(255) as u8;
        dst[1] = sg.min(255) as u8;
        dst[2] = sr.min(255) as u8;
        dst[3] = sa.min(255) as u8;
        return;
    }
    let inv_da = 255 - da;
    dst[0] = (dst[0] as u32 + (sb * inv_da + 127) / 255).min(255) as u8;
    dst[1] = (dst[1] as u32 + (sg * inv_da + 127) / 255).min(255) as u8;
    dst[2] = (dst[2] as u32 + (sr * inv_da + 127) / 255).min(255) as u8;
    dst[3] = (da + (sa * inv_da + 127) / 255).min(255) as u8;
}

// The bitmap owns its pixels. AppKit takes a snapshot before the next draw.
pub struct LayeredSurface {
    canvas: Canvas,
    pub width: i32,
    pub height: i32,
    scale: i32,
    draw_count: Rc<Cell<u32>>,
}
impl Drop for LayeredSurface {
    fn drop(&mut self) {
        unsafe { pal_free(self.canvas) }
    }
}
impl LayeredSurface {
    pub fn new(ctx: &D2dContext, width: i32, height: i32) -> Result<Self, String> {
        Self::new_scaled(ctx, width, height, 1)
    }
    pub fn new_scaled(ctx: &D2dContext, width: i32, height: i32, scale: i32) -> Result<Self, String> {
        if width <= 0 || height <= 0 {
            return Err("Invalid surface size".into());
        }
        let scale = scale.clamp(1, 2);
        let canvas = unsafe {
            if scale == 1 {
                pal_canvas(width, height)
            } else {
                pal_canvas_scaled(width, height, scale)
            }
        };
        if canvas.is_null() {
            return Err("Bitmap allocation failed".into());
        }
        Ok(Self {
            canvas,
            width,
            height,
            scale,
            draw_count: Rc::clone(&ctx.draw_count),
        })
    }
    pub fn resize_if_needed(&mut self, ctx: &D2dContext, w: i32, h: i32) -> Result<(), String> {
        self.resize_scaled(ctx, w, h, self.scale)
    }
    pub fn resize_scaled(
        &mut self,
        ctx: &D2dContext,
        w: i32,
        h: i32,
        scale: i32,
    ) -> Result<(), String> {
        let scale = scale.clamp(1, 2);
        if (w, h, scale) != (self.width, self.height, self.scale) {
            *self = Self::new_scaled(ctx, w, h, scale)?
        }
        Ok(())
    }
    pub fn sync_scale(&mut self, ctx: &D2dContext, scale: i32) -> bool {
        let scale = scale.clamp(1, 2);
        if self.scale == scale {
            return false;
        }
        if let Ok(next) = Self::new_scaled(ctx, self.width, self.height, scale) {
            *self = next;
            return true;
        }
        false
    }
    fn backing_byte_len(&self) -> Option<usize> {
        let bw = self.width.checked_mul(self.scale)?;
        let bh = self.height.checked_mul(self.scale)?;
        usize::try_from(bw)
            .ok()?
            .checked_mul(usize::try_from(bh).ok()?)?
            .checked_mul(4)
    }
    pub fn copy_bgra_bytes(&self) -> Vec<u8> {
        let Some(len) = self.backing_byte_len() else {
            return Vec::new();
        };
        if len == 0 {
            return Vec::new();
        }
        let ptr = unsafe { pal_bytes(self.canvas) };
        if ptr.is_null() {
            return Vec::new();
        }
        unsafe { std::slice::from_raw_parts(ptr, len).to_vec() }
    }
    pub fn restore_bgra_bytes(&self, bytes: &[u8]) -> bool {
        let Some(len) = self.backing_byte_len() else {
            return false;
        };
        if bytes.len() != len {
            return false;
        }
        let ptr = unsafe { pal_bytes(self.canvas) as *mut u8 };
        if ptr.is_null() {
            return false;
        }
        unsafe {
            std::ptr::copy_nonoverlapping(bytes.as_ptr(), ptr, len);
        }
        true
    }
    pub fn release_d2d_target(&self) {}
    pub fn has_d2d_target(&self) -> bool {
        false
    }
    pub fn present(&self, id: i32, x: i32, y: i32, alpha: f32, interactive: bool) {
        unsafe {
            pal_present(
                self.canvas,
                id,
                x,
                y,
                self.width,
                self.height,
                alpha,
                interactive,
            )
        }
    }
    pub fn hide(id: i32) {
        unsafe { pal_present(std::ptr::null_mut(), id, 0, 0, 0, 0, 0., false) }
    }
    pub fn clear_dib(&self) {
        unsafe {
            pal_shape(
                self.canvas,
                0,
                0.,
                0.,
                self.width as f32,
                self.height as f32,
                0.,
                0.,
                0,
            )
        }
    }
    pub fn begin_draw(&self) {
        self.draw_count.set(self.draw_count.get().saturating_add(1));
        self.clear_dib();
    }
    pub fn begin_draw_no_clear(&self) {
        self.draw_count.set(self.draw_count.get().saturating_add(1));
    }
    pub fn end_draw_to_dib(&self) -> Result<(), String> {
        Ok(())
    }
    pub fn draw_text(&self, t: &str, f: &Format, x: f32, y: f32, w: f32, h: f32, c: ColorF) {
        unsafe {
            pal_text(
                self.canvas,
                t.as_ptr(),
                t.len(),
                f,
                x,
                y,
                w,
                h,
                c.packed(),
                std::ptr::null_mut(),
            )
        }
    }
    pub fn draw_polyline_round(
        &self,
        ctx: &D2dContext,
        pts: &[(f32, f32)],
        ox: f32,
        oy: f32,
        l: f32,
        c: ColorF,
    ) {
        if pts.len() == 1 {
            self.fill_circle(pts[0].0 - ox, pts[0].1 - oy, l / 2., c);
        }
        for pair in pts.windows(2) {
            self.draw_line_round(
                ctx,
                pair[0].0 - ox,
                pair[0].1 - oy,
                pair[1].0 - ox,
                pair[1].1 - oy,
                l,
                c,
            )
        }
    }
    pub fn fill_rect(&self, x: f32, y: f32, w: f32, h: f32, c: ColorF) {
        unsafe { pal_shape(self.canvas, 1, x, y, w, h, 0., 0., c.packed()) }
    }
    pub fn stroke_rect(&self, x: f32, y: f32, w: f32, h: f32, l: f32, c: ColorF) {
        unsafe { pal_shape(self.canvas, 2, x, y, w, h, 0., l, c.packed()) }
    }
    pub fn fill_rounded_rect(&self, x: f32, y: f32, w: f32, h: f32, r: f32, c: ColorF) {
        unsafe { pal_shape(self.canvas, 1, x, y, w, h, r, 0., c.packed()) }
    }
    pub fn stroke_rounded_rect(&self, x: f32, y: f32, w: f32, h: f32, r: f32, l: f32, c: ColorF) {
        unsafe { pal_shape(self.canvas, 2, x, y, w, h, r, l, c.packed()) }
    }
    pub fn draw_line(&self, x: f32, y: f32, w: f32, h: f32, l: f32, c: ColorF) {
        unsafe { pal_shape(self.canvas, 3, x, y, w, h, 0., l, c.packed()) }
    }
    pub fn draw_line_round(
        &self,
        _: &D2dContext,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        l: f32,
        c: ColorF,
    ) {
        unsafe { pal_shape(self.canvas, 4, x, y, w, h, 0., l, c.packed()) }
    }
    pub fn fill_circle(&self, x: f32, y: f32, r: f32, c: ColorF) {
        unsafe { pal_shape(self.canvas, 5, x, y, 0., 0., r, 0., c.packed()) }
    }
    pub fn stroke_circle(&self, x: f32, y: f32, r: f32, l: f32, c: ColorF) {
        unsafe { pal_shape(self.canvas, 6, x, y, 0., 0., r, l, c.packed()) }
    }
    pub fn push_clip(&self, x: f32, y: f32, w: f32, h: f32) {
        unsafe { pal_shape(self.canvas, 7, x, y, w, h, 0., 0., 0) }
    }
    pub fn pop_clip(&self) {
        unsafe { pal_shape(self.canvas, 8, 0., 0., 0., 0., 0., 0., 0) }
    }
    pub fn begin_diamond(&self, x: f32, y: f32) {
        unsafe { pal_shape(self.canvas, 9, x, y, 0., 0., 0., 0., 0) }
    }
    pub fn end_diamond(&self) {
        unsafe { pal_shape(self.canvas, 8, 0., 0., 0., 0., 0., 0., 0) }
    }
    #[allow(clippy::too_many_arguments)]
    pub fn blit_pbgra_nearest_under(
        &self,
        sw: u32,
        sh: u32,
        data: &[u8],
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        a: f32,
    ) {
        let Some(src_len) = (sw as usize)
            .checked_mul(sh as usize)
            .and_then(|n| n.checked_mul(4))
        else {
            return;
        };
        if sw == 0 || sh == 0 || w <= 0.0 || h <= 0.0 || a <= 0.0 || data.len() < src_len {
            return;
        }
        let op = (a.clamp(0.0, 1.0) * 255.0).round() as u32;
        if op == 0 {
            return;
        }
        let ptr = unsafe { pal_bytes(self.canvas) as *mut u8 };
        if ptr.is_null() {
            return;
        }
        let Some(bw) = self.width.checked_mul(self.scale) else {
            return;
        };
        let Some(bh) = self.height.checked_mul(self.scale) else {
            return;
        };
        let sc = self.scale as f32;
        let dx = x * sc;
        let dy = y * sc;
        let dw = w * sc;
        let dh = h * sc;
        let ix0 = ((dx - 0.5).ceil() as i32).clamp(0, bw);
        let iy0 = ((dy - 0.5).ceil() as i32).clamp(0, bh);
        let ix1 = ((dx + dw - 0.5).ceil() as i32).clamp(ix0, bw);
        let iy1 = ((dy + dh - 0.5).ceil() as i32).clamp(iy0, bh);
        if ix1 <= ix0 || iy1 <= iy0 {
            return;
        }
        let inv_dw = sw as f32 / dw;
        let inv_dh = sh as f32 / dh;
        let Some(src_stride) = (sw as usize).checked_mul(4) else {
            return;
        };
        let Some(dst_stride) = (bw as usize).checked_mul(4) else {
            return;
        };
        let Some(dst_len) = self.backing_byte_len() else {
            return;
        };
        let dst_buf = unsafe { std::slice::from_raw_parts_mut(ptr, dst_len) };
        for py in iy0..iy1 {
            let sy = (((py as f32 + 0.5 - dy) * inv_dh).floor() as i32).clamp(0, sh as i32 - 1);
            let srow = &data[(sy as usize) * src_stride..(sy as usize + 1) * src_stride];
            let doff_row = (py as usize) * dst_stride;
            for px in ix0..ix1 {
                let d_off = doff_row + (px as usize) * 4;
                if dst_buf[d_off + 3] == 255 {
                    continue;
                }
                let sx = (((px as f32 + 0.5 - dx) * inv_dw).floor() as i32).clamp(0, sw as i32 - 1);
                let s_off = (sx as usize) * 4;
                let sa = srow[s_off + 3] as u32;
                if sa == 0 {
                    continue;
                }
                blend_pbgra_under_px(
                    &mut dst_buf[d_off..d_off + 4],
                    srow[s_off] as u32,
                    srow[s_off + 1] as u32,
                    srow[s_off + 2] as u32,
                    sa,
                    op,
                );
            }
        }
    }
    #[allow(clippy::too_many_arguments)]
    pub fn blit_pbgra_linear_under(
        &self,
        sw: u32,
        sh: u32,
        data: &[u8],
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        a: f32,
    ) {
        let Some(src_len) = (sw as usize)
            .checked_mul(sh as usize)
            .and_then(|n| n.checked_mul(4))
        else {
            return;
        };
        if sw == 0 || sh == 0 || w <= 0.0 || h <= 0.0 || a <= 0.0 || data.len() < src_len {
            return;
        }
        let op = (a.clamp(0.0, 1.0) * 255.0).round() as u32;
        if op == 0 {
            return;
        }
        let ptr = unsafe { pal_bytes(self.canvas) as *mut u8 };
        if ptr.is_null() {
            return;
        }
        let Some(dst_len) = self.backing_byte_len() else {
            return;
        };
        let Some(bw) = self.width.checked_mul(self.scale) else {
            return;
        };
        let Some(bh) = self.height.checked_mul(self.scale) else {
            return;
        };
        let sc = self.scale as f32;
        let dx = x * sc;
        let dy = y * sc;
        let dw = w * sc;
        let dh = h * sc;
        let ix0 = ((dx - 0.5).ceil() as i32).clamp(0, bw);
        let iy0 = ((dy - 0.5).ceil() as i32).clamp(0, bh);
        let ix1 = ((dx + dw - 0.5).ceil() as i32).clamp(ix0, bw);
        let iy1 = ((dy + dh - 0.5).ceil() as i32).clamp(iy0, bh);
        if ix1 <= ix0 || iy1 <= iy0 {
            return;
        }
        let sw_i = sw as i32;
        let sh_i = sh as i32;
        let inv_dw = (sw as f32) / dw;
        let inv_dh = (sh as f32) / dh;
        let Some(src_stride) = (sw as usize).checked_mul(4) else {
            return;
        };
        let Some(dst_stride) = (bw as usize).checked_mul(4) else {
            return;
        };

        let span_w = (ix1 - ix0) as usize;
        let mut x_samples = Vec::with_capacity(span_w);
        for px in ix0..ix1 {
            let fx = (px as f32 + 0.5 - dx) * inv_dw - 0.5;
            let (x0, x1, wx1) = if fx <= 0.0 {
                (0usize, 0usize, 0u32)
            } else if fx >= (sw_i - 1) as f32 {
                let last = (sw_i - 1) as usize * 4;
                (last, last, 0u32)
            } else {
                let xi = fx.floor() as i32;
                let frac = ((fx - xi as f32) * 256.0).round() as u32;
                ((xi as usize) * 4, ((xi + 1) as usize) * 4, frac.min(256))
            };
            x_samples.push((x0, x1, wx1));
        }

        let dst_buf = unsafe { std::slice::from_raw_parts_mut(ptr, dst_len) };
        for py in iy0..iy1 {
            let fy = (py as f32 + 0.5 - dy) * inv_dh - 0.5;
            let (y0, y1, wy1) = if fy <= 0.0 {
                (0usize, 0usize, 0u32)
            } else if fy >= (sh_i - 1) as f32 {
                let last = (sh_i - 1) as usize;
                (last, last, 0u32)
            } else {
                let yi = fy.floor() as i32;
                let frac = ((fy - yi as f32) * 256.0).round() as u32;
                (yi as usize, (yi + 1) as usize, frac.min(256))
            };
            let wy0 = 256 - wy1;
            let row0 = &data[y0 * src_stride..(y0 + 1) * src_stride];
            let row1 = &data[y1 * src_stride..(y1 + 1) * src_stride];
            let doff_row = (py as usize) * dst_stride;

            for (k, &(x0, x1, wx1)) in x_samples.iter().enumerate() {
                let d_off = doff_row + ((ix0 as usize) + k) * 4;
                if dst_buf[d_off + 3] == 255 {
                    continue;
                }
                let wx0 = 256 - wx1;
                let w00 = wx0 * wy0;
                let w10 = wx1 * wy0;
                let w01 = wx0 * wy1;
                let w11 = wx1 * wy1;

                let sa = (row0[x0 + 3] as u32 * w00
                    + row0[x1 + 3] as u32 * w10
                    + row1[x0 + 3] as u32 * w01
                    + row1[x1 + 3] as u32 * w11
                    + 32768)
                    >> 16;
                if sa == 0 {
                    continue;
                }
                let sb = (row0[x0] as u32 * w00
                    + row0[x1] as u32 * w10
                    + row1[x0] as u32 * w01
                    + row1[x1] as u32 * w11
                    + 32768)
                    >> 16;
                let sg = (row0[x0 + 1] as u32 * w00
                    + row0[x1 + 1] as u32 * w10
                    + row1[x0 + 1] as u32 * w01
                    + row1[x1 + 1] as u32 * w11
                    + 32768)
                    >> 16;
                let sr = (row0[x0 + 2] as u32 * w00
                    + row0[x1 + 2] as u32 * w10
                    + row1[x0 + 2] as u32 * w01
                    + row1[x1 + 2] as u32 * w11
                    + 32768)
                    >> 16;

                blend_pbgra_under_px(&mut dst_buf[d_off..d_off + 4], sb, sg, sr, sa, op);
            }
        }
    }
    #[allow(clippy::too_many_arguments)]
    pub fn blit_pbgra_nearest(
        &self,
        sw: u32,
        sh: u32,
        data: &[u8],
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        a: f32,
    ) {
        self.draw_pbgra_nearest(sw, sh, data, x, y, w, h, a);
    }
    #[allow(clippy::too_many_arguments)]
    pub fn blit_pbgra_linear(
        &self,
        sw: u32,
        sh: u32,
        data: &[u8],
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        a: f32,
    ) {
        self.draw_pbgra_linear(sw, sh, data, x, y, w, h, a);
    }
    #[allow(clippy::too_many_arguments)]
    pub fn blit_pbgra_linear_clipped(
        &self,
        sw: u32,
        sh: u32,
        data: &[u8],
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        a: f32,
        clip: Option<[f32; 4]>,
    ) {
        if let Some([cx0, cy0, cx1, cy1]) = clip {
            self.push_clip(cx0, cy0, (cx1 - cx0).max(0.0), (cy1 - cy0).max(0.0));
            self.draw_pbgra_linear(sw, sh, data, x, y, w, h, a);
            self.pop_clip();
        } else {
            self.draw_pbgra_linear(sw, sh, data, x, y, w, h, a);
        }
    }
    pub fn draw_pbgra_nearest(
        &self,
        sw: u32,
        sh: u32,
        data: &[u8],
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        a: f32,
    ) {
        if sw > 0
            && sh > 0
            && (sw as usize)
                .checked_mul(sh as usize)
                .is_some_and(|n| n <= data.len() / 4)
        {
            unsafe { pal_bitmap(self.canvas, data.as_ptr(), sw, sh, x, y, w, h, a, false) }
        }
    }
    pub fn draw_pbgra_linear(
        &self,
        sw: u32,
        sh: u32,
        data: &[u8],
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        a: f32,
    ) {
        if sw > 0
            && sh > 0
            && (sw as usize)
                .checked_mul(sh as usize)
                .is_some_and(|n| n <= data.len() / 4)
        {
            unsafe { pal_bitmap(self.canvas, data.as_ptr(), sw, sh, x, y, w, h, a, true) }
        }
    }
}
impl LayeredSurface {
    pub fn context(&self) -> Canvas {
        self.canvas
    }
    pub fn restore(&self, data: &[u8], rect: [i32; 4], dim: bool) {
        let Some(expected) = (self.width as usize)
            .checked_mul(self.height as usize)
            .and_then(|n| n.checked_mul(4))
        else {
            return;
        };
        if data.len() < expected {
            return;
        }
        let [x, y, r, b] = rect;
        self.push_clip(x as f32, y as f32, (r - x) as f32, (b - y) as f32);
        self.draw_pbgra_nearest(
            self.width as u32,
            self.height as u32,
            data,
            0.,
            0.,
            self.width as f32,
            self.height as f32,
            1.,
        );
        if dim {
            self.fill_rect(
                x as f32,
                y as f32,
                (r - x) as f32,
                (b - y) as f32,
                ColorF::rgba(0, 0, 0, 115),
            )
        }
        self.pop_clip()
    }
    pub fn alpha_blend_to_dc(&self, dc: Canvas, x: i32, y: i32) {
        extern "C" {
            fn pal_blend(dst: Canvas, src: Canvas, x: i32, y: i32);
        }
        unsafe { pal_blend(dc, self.canvas, x, y) }
    }
    pub fn fill_triangle(
        &self,
        _: &D2dContext,
        a: (f32, f32),
        b: (f32, f32),
        c: (f32, f32),
        col: ColorF,
    ) {
        extern "C" {
            fn pal_triangle(dst: Canvas, points: *const f32, c: u32);
        }
        unsafe {
            pal_triangle(
                self.canvas,
                [a.0, a.1, b.0, b.1, c.0, c.1].as_ptr(),
                col.packed(),
            )
        }
    }
    pub fn draw_dashed_rect(
        &self,
        _: &D2dContext,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        width: f32,
        dash: f32,
        gap: f32,
        col: ColorF,
    ) {
        extern "C" {
            fn pal_dashed(
                dst: Canvas,
                x: f32,
                y: f32,
                w: f32,
                h: f32,
                width: f32,
                dash: f32,
                gap: f32,
                c: u32,
            );
        }
        unsafe { pal_dashed(self.canvas, x, y, w, h, width, dash, gap, col.packed()) }
    }
}
