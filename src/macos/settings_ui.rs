extern "C" {
    fn pal_panel_open(id: i32, x: i32, y: i32, w: i32, h: i32, en: bool);
    fn pal_panel_close(id: i32);
    fn pal_panel_frame(id: i32, pixels: *const u8, w: usize, h: usize);
    fn pal_panel_style(id: i32, dark: bool, en: bool);
    fn pal_mods() -> u32;
}
fn apply_mac_panel_cursor(icon: egui::CursorIcon) {
    let kind = match icon {
        egui::CursorIcon::PointingHand => 1,
        egui::CursorIcon::Text => 2,
        egui::CursorIcon::ResizeVertical | egui::CursorIcon::ResizeNorth | egui::CursorIcon::ResizeSouth => 3,
        egui::CursorIcon::ResizeHorizontal | egui::CursorIcon::ResizeEast | egui::CursorIcon::ResizeWest => 4,
        egui::CursorIcon::Crosshair => 5,
        egui::CursorIcon::Grab => 6,
        egui::CursorIcon::Grabbing => 7,
        _ => 0,
    };
    crate::macos::set_cursor(kind);
}
fn current_modifiers() -> Modifiers {
    let v = if cfg!(test) { 0 } else { unsafe { pal_mods() } };
    Modifiers {
        alt: v & 8 != 0,
        ctrl: v & 4 != 0,
        shift: v & 2 != 0,
        mac_cmd: v & 16 != 0,
        command: v & 16 != 0,
    }
}
#[no_mangle]
extern "C" fn rust_panel(id: i32, kind: i32, x: f32, y: f32, key: u32, p: *const u8, n: usize) {
    let slot = match id {
        0 => &SETTINGS_WIN,
        1 => &QUICK_WIN,
        2 => &FILE_WIN,
        _ => return,
    };
    slot.with(|cell| {
        let Ok(mut guard) = cell.try_borrow_mut() else {
            return;
        };
        if kind == 9 {
            if let Some(win) = guard.take() {
                if id == 0 {
                    win.preview_flag.store(false, Ordering::Relaxed);
                    let mut s = win.shared_settings.lock().unwrap();
                    s.settings_win_w = Some((win.width as f32 / win.dpi_scale).round() as u32);
                    s.settings_win_h = Some((win.height as f32 / win.dpi_scale).round() as u32);
                    let _ = storage::save_settings_file(&s);
                    win.bus.send(AppEvent::SettingsUpdated(s.clone()));
                }
            }
            return;
        }
        let Some(win) = guard.as_mut() else { return };
        let modifiers = current_modifiers();
        let pos = Pos2::new(x, y);
        match kind {
            0 => {
                // AppKit sends pointer positions and window bounds in points.
                // Keep the software framebuffer at the current display's pixel density.
                let scale = if x.max(y) <= 4096. && x * y <= 4_000_000. {
                    key.clamp(1, 2) as f32
                } else {
                    1.
                };
                let (w, h) = ((x * scale).round() as usize, (y * scale).round() as usize);
                if w == 0 || h == 0 || w > 8192 || h > 8192 {
                    return;
                }
                if (w, h, scale) != (win.width, win.height, win.dpi_scale) {
                    win.dirty = true;
                    win.dpi_scale = scale;
                    win.width = w;
                    win.height = h;
                    win.fb.resize(w * h, [0; 4]);
                }
                {
                    let current = win.shared_settings.lock().unwrap();
                    win.settings.pos_x = current.pos_x;
                    win.settings.pos_y = current.pos_y;
                }
                if !win.needs_timer_frame()
                    && win.pending_events.is_empty()
                    && !win.ctx.has_requested_repaint()
                    && win.tab != SettingsTab::Updates
                {
                    return;
                }
                win.render_frame();
                unsafe { pal_panel_frame(id, win.fb.as_ptr().cast(), w, h) }
            }
            1 => {
                win.pending_events.push(Event::PointerMoved(pos));
                apply_mac_panel_cursor(win.cursor_icon);
            }
            2 | 3 => {
                win.pending_events.push(Event::PointerMoved(pos));
                win.pending_events.push(Event::PointerButton {
                    pos,
                    button: PointerButton::Primary,
                    pressed: kind == 2,
                    modifiers,
                });
                apply_mac_panel_cursor(win.cursor_icon);
            }
            7 => {
                win.pending_events.push(Event::PointerMoved(pos));
                win.pending_events.push(Event::PointerButton {
                    pos,
                    button: PointerButton::Secondary,
                    pressed: key != 0,
                    modifiers,
                });
            }
            8 => {
                win.pending_events.push(Event::PointerGone);
            }
            4 => win.pending_events.push(Event::MouseWheel {
                phase: egui::TouchPhase::Move,
                unit: egui::MouseWheelUnit::Point,
                delta: Vec2::new(x, y),
                modifiers,
            }),
            5 | 6 => {
                if kind == 5 && win.handle_hotkey_record(key) {
                    return;
                }
                if kind == 5 && modifiers.command && matches!(key, 67 | 86 | 88) {
                    win.pending_events.push(match key {
                        67 => Event::Copy,
                        88 => Event::Cut,
                        _ => Event::Paste(crate::macos::string(1)),
                    });
                    return;
                }
                if let Some(k) = vk_to_egui_key(key) {
                    win.pending_events.push(Event::Key {
                        key: k,
                        physical_key: None,
                        pressed: kind == 5,
                        repeat: false,
                        modifiers,
                    });
                }
                if kind == 5 && n > 0 && !modifiers.command && !modifiers.ctrl {
                    let text = String::from_utf8_lossy(unsafe { std::slice::from_raw_parts(p, n) });
                    if text
                        .chars()
                        .all(|c| !c.is_control() && !(0xf700..=0xf8ff).contains(&(c as u32)))
                    {
                        win.pending_events.push(Event::Text(text.into_owned()));
                    }
                }
            }
            _ => {}
        }
    });
    if run_pending_file_dialog(slot) {
        slot.with(|cell| {
            if let Ok(mut guard) = cell.try_borrow_mut() {
                if let Some(win) = guard.as_mut() {
                    win.render_frame();
                    unsafe { pal_panel_frame(id, win.fb.as_ptr().cast(), win.width, win.height) }
                }
            }
        });
    }
}
