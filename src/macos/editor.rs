use std::ffi::c_void;
extern "C" {
    fn pal_mods() -> u32;
    fn pal_editor(canvas: *mut c_void);
    fn pal_editor_close();
    fn pal_color();
    fn pal_png(ptr: *const u8, len: usize) -> bool;
}
fn shift_down() -> bool {
    unsafe { pal_mods() & 2 != 0 }
}
fn ctrl_down() -> bool {
    unsafe { pal_mods() & 20 != 0 }
}
pub fn open_editor(
    bus: EventBus,
    lang: Lang,
    capture: ScreenCapture,
    full: bool,
    d: f32,
) -> Result<(), String> {
    let ptr = (capture.cursor_x, capture.cursor_y);
    let sel = full.then(|| {
        let m = monitor_at_pt(&capture, ptr.0, ptr.1);
        [m.x, m.y, m.x + m.w, m.y + m.h]
    });
    let state = ShotState::new(bus, lang, capture, d, sel, ptr)?;
    SHOT_STATE.with_borrow_mut(|s| *s = Some(Box::new(state)));
    flush_paint((), true);
    Ok(())
}
fn close_editor() {
    SHOT_STATE.with_borrow_mut(|s| *s = None);
    unsafe { pal_editor_close() }
}
fn flush_paint(_: (), _: bool) {
    SHOT_STATE.with_borrow_mut(|cell| {
        if let Some(st) = cell {
            st.composite_pending();
            unsafe { pal_editor(st.canvas.context()) }
        }
    });
}
fn run_custom_color(_: ()) {
    unsafe { pal_color() }
}
fn run_copy() {
    export(false)
}
fn run_save() {
    export(true)
}
fn export(save: bool) {
    let data = SHOT_STATE.with_borrow_mut(|s| {
        let st = s.as_mut()?;
        let (pixels, w, h) = st.export_selection_bgra().ok()?;
        Some((
            screenshot::encode_bgra_to_png(&pixels, w, h).ok()?,
            st.bus.clone(),
        ))
    });
    let Some((bytes, bus)) = data else { return };
    if save {
        unsafe { pal_editor(std::ptr::null_mut()) }
        let file = rfd::FileDialog::new()
            .add_filter("PNG", &["png"])
            .set_file_name(
                &chrono::Local::now()
                    .format("Pixel Pal %Y-%m-%d %H-%M-%S.png")
                    .to_string(),
            )
            .save_file();
        let Some(path) = file else {
            flush_paint((), true);
            return;
        };
        if std::fs::write(path, &bytes).is_err() {
            flush_paint((), true);
            return;
        }
    } else {
        if !unsafe { pal_png(bytes.as_ptr(), bytes.len()) } {
            return;
        }
        crate::watcher::mark_current_clipboard_as_self();
    }
    bus.send(AppEvent::ScreenshotDone { saved: save });
    close_editor();
}
#[no_mangle]
extern "C" fn rust_editor(kind: i32, x: i32, y: i32, value: u32) {
    if !is_open() {
        return;
    }
    let event = match kind {
        0 => EditorInput::Double,
        1 => EditorInput::Down,
        2 => EditorInput::Move,
        3 => EditorInput::Up,
        4 => EditorInput::Cancel,
        5 => EditorInput::Wheel,
        6 => EditorInput::Text,
        7 => EditorInput::Key,
        8 => {
            SHOT_STATE.with_borrow_mut(|s| {
                if let Some(st) = s {
                    st.set_color([(value >> 16) as u8, (value >> 8) as u8, value as u8], true);
                    st.full_dirty = true;
                }
            });
            flush_paint((), true);
            return;
        }
        _ => return,
    };
    editor_input((), event, x, y, value as usize)
}
impl ShotState {
    fn schedule_repaint(&mut self, full: bool, _: bool) -> bool {
        if full || self.sel.is_none() || self.last_overlay_bounds.is_none() {
            self.full_dirty = true;
        } else if let Some(rect) = self.estimate_overlay_bounds() {
            self.dirty_rect = Some(Self::union_rect(self.last_overlay_bounds, rect));
        } else {
            self.full_dirty = true
        }
        true
    }
    fn draw_gdi_dashed_border(&self, _: *mut c_void, x: i32, y: i32, r: i32, b: i32) {
        self.canvas.draw_dashed_rect(
            &self.d2d,
            x as f32,
            y as f32,
            (r - x) as f32,
            (b - y) as f32,
            self.dpi_scale,
            5. * self.dpi_scale,
            3. * self.dpi_scale,
            ColorF::rgb(56, 189, 248),
        )
    }
    fn draw_gdi_handles(&self, _: *mut c_void, _: i32, _: i32, _: i32, _: i32) {
        if let Some(points) = self.handle_rects() {
            let d = self.dpi_scale;
            for (x, y) in points {
                self.canvas.fill_rect(
                    x - 4. * d,
                    y - 4. * d,
                    8. * d,
                    8. * d,
                    ColorF::rgb(7, 11, 19),
                );
                self.canvas.fill_rect(
                    x - 3. * d,
                    y - 3. * d,
                    6. * d,
                    6. * d,
                    ColorF::rgb(56, 189, 248),
                );
            }
        }
    }
    fn draw_gdi_size_badge(
        &self,
        _: *mut c_void,
        x: i32,
        y: i32,
        w: i32,
        h: i32,
        mon: MonitorRect,
    ) -> [i32; 4] {
        let (label, l, t, bw, bh) = self.compute_badge_box(x, y, w, h, mon);
        self.canvas.fill_rect(
            l as f32,
            t as f32,
            bw as f32,
            bh as f32,
            ColorF::rgb(15, 23, 42),
        );
        if let Ok(fmt) = self.d2d.make_text_format(
            "Consolas",
            12. * self.dpi_scale,
            true,
            false,
            TextAlign::Center,
            true,
            false,
        ) {
            self.canvas.draw_text(
                &label,
                &fmt,
                l as f32,
                t as f32,
                bw as f32,
                bh as f32,
                ColorF::rgb(255, 255, 255),
            );
        }
        [l, t, l + bw, t + bh]
    }
}

#[test]
fn export_preserves_bgra_orientation_and_offsets() {
    let (bus, _) = EventBus::new();
    let capture = ScreenCapture {
        vx: 0,
        vy: 0,
        width: 800,
        height: 600,
        bgra: vec![255; 800 * 600 * 4],
        monitors: vec![MonitorRect {
            x: 0,
            y: 0,
            w: 800,
            h: 600,
        }],
        cursor_x: 120,
        cursor_y: 160,
    };
    let mut state = ShotState::new(
        bus,
        Lang::Ru,
        capture,
        1.,
        Some([100, 100, 500, 450]),
        (120, 160),
    )
    .unwrap();
    state.annotations.push(Annotation::Rect {
        x0: 110.,
        y0: 110.,
        x1: 150.,
        y1: 140.,
        color: [255, 0, 0],
        width: 2.,
        filled: true,
    });
    state.composite_pending();
    assert!(!state.ui_hits.is_empty());
    let (bytes, w, h) = state.export_selection_bgra().unwrap();
    assert_eq!((w, h), (400, 350));
    let pixel = |x: usize, y: usize| {
        let i = (y * 400 + x) * 4;
        &bytes[i..i + 4]
    };
    assert_eq!(pixel(20, 18), [0, 0, 255, 255]);
    assert_eq!(pixel(20, 330), [255; 4]);
}
