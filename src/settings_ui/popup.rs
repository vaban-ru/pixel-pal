//! Pixel Hub companion popups. Coordinates are logical pixels, the Win32 region is physical.
use super::*;
use crate::{
    file_actions::{self, Action, DropMenu},
    i18n::{files, tr},
    reminders,
    win_monitor::MonitorRect,
};
use chrono::Local;
use egui::emath::GuiRounding;

const BG: Color32 = Color32::from_rgb(16, 22, 36);
const EDGE: Color32 = Color32::from_rgb(56, 189, 248);
const INK: Color32 = Color32::from_rgb(241, 245, 249);
const MUTED: Color32 = Color32::from_rgb(148, 163, 184);
const LINE: Color32 = Color32::from_rgb(51, 65, 85);
const DARK: Color32 = Color32::from_rgb(7, 16, 31);
const RED: Color32 = Color32::from_rgb(252, 128, 138);
const WIDTH: f32 = 358.;
const TAIL: f32 = 9.;

#[derive(Default)]
pub(super) struct Panel {
    files: Option<DropMenu>,
    actions: Vec<Action>,
    selected: Option<usize>,
    below: bool,
    tip: Option<f32>,
}

impl Panel {
    pub(super) fn new(files: Option<DropMenu>) -> Self {
        let actions = files
            .as_ref()
            .map(|f| file_actions::options(&f.paths, f.trash))
            .unwrap_or_default();
        Self {
            files,
            actions,
            ..Default::default()
        }
    }

    fn height(&self) -> f32 {
        if self.files.is_none() {
            234.
        } else if self.actions.contains(&Action::Webp) {
            274.
        } else {
            136.
        }
    }

    pub(super) fn layout(&mut self, pet: (i32, i32, i32), area: MonitorRect, d: f32) -> (i32, i32, i32, i32) {
        let w = (WIDTH * d).round() as i32;
        let h = ((self.height() + TAIL) * d).round() as i32;
        let x = (pet.0 - w / 2).clamp(area.x, area.x + (area.w - w).max(0));
        let above = pet.1 - area.y;
        let below = area.y + area.h - pet.2;
        self.below = above < h && below > above;
        let y = if self.below { pet.2 } else { pet.1 - h };
        self.tip = Some(((pet.0 - x) as f32 / d).clamp(18., WIDTH - 18.));
        (x, y.clamp(area.y, area.y + (area.h - h).max(0)), w, h)
    }

    #[cfg(windows)]
    pub(super) unsafe fn place(&mut self, hwnd: HWND, pet: (i32, i32, i32), d: f32) {
        use windows::Win32::{
            Foundation::POINT,
            Graphics::Gdi::{CreatePolygonRgn, DeleteObject, SetWindowRgn, WINDING},
        };
        let area = crate::win_monitor::get_monitor_work_area_for_point(pet.0, pet.1).work;
        let (x, y, w, h) = self.layout(pet, area, d);
        let _ = SetWindowPos(hwnd, HWND::default(), x, y, w, h, SWP_NOZORDER);
        let cx = (self.tip.unwrap() * d).round() as i32;
        let t = (TAIL * d).round() as i32;
        let pts = [
            (0, 0),
            (w, 0),
            (w, h - t),
            (cx + t, h - t),
            (cx, h),
            (cx - t, h - t),
            (0, h - t),
        ]
        .map(|(x, y)| POINT {
            x,
            y: if self.below { h - y } else { y },
        });
        let region = CreatePolygonRgn(&pts, WINDING);
        if !region.is_invalid() && SetWindowRgn(hwnd, region, true) == 0 {
            let _ = DeleteObject(region);
        }
    }

    fn pick(&mut self, ui: &egui::Ui) -> Option<Action> {
        let len = self.actions.len();
        if len == 0 {
            return None;
        }
        ui.input_mut(|i| {
            if i.consume_key(Modifiers::NONE, Key::ArrowDown)
                || i.consume_key(Modifiers::NONE, Key::ArrowRight)
                || i.consume_key(Modifiers::NONE, Key::Tab)
            {
                self.selected = Some(self.selected.map_or(0, |n| (n + 1) % len));
            } else if i.consume_key(Modifiers::NONE, Key::ArrowUp)
                || i.consume_key(Modifiers::NONE, Key::ArrowLeft)
            {
                self.selected = Some((self.selected.unwrap_or(0) + len - 1) % len);
            } else if i.pointer.delta() != Vec2::ZERO {
                self.selected = None;
            }
            if i.consume_key(Modifiers::NONE, Key::Enter) {
                self.selected.map(|n| self.actions[n])
            } else {
                None
            }
        })
    }
}

fn font(size: f32) -> egui::FontId {
    egui::FontId::new(size, FontFamily::Name("hub".into()))
}
fn rect(x: f32, y: f32, w: f32, h: f32) -> Rect {
    Rect::from_min_size(Pos2::new(x, y), Vec2::new(w, h))
}
fn outline(p: &egui::Painter, r: Rect, c: Color32) {
    p.rect_stroke(r, 0, Stroke::new(2.0_f32, c), StrokeKind::Inside);
}
// Consolas includes asymmetric line padding. Align the actual glyphs with
// the icon center, including small right-hand labels and fractional DPI.
fn text(p: &egui::Painter, r: Rect, s: &str, size: f32, c: Color32, align: Align) {
    if s.trim().is_empty() {
        return;
    }
    let galley = p.layout_no_wrap(s.to_owned(), font(size), c);
    let bounds = galley.mesh_bounds;
    if !bounds.is_finite() {
        return;
    }
    let x = match align {
        Align::Min => r.left() - bounds.left(),
        Align::Center => r.center().x - bounds.center().x,
        Align::Max => r.right() - bounds.right(),
    };
    let origin = Pos2::new(x, r.center().y - bounds.center().y);
    p.with_clip_rect(r)
        .galley(origin.round_to_pixels(p.pixels_per_point()), galley, c);
}

fn frame(ui: &egui::Ui, panel: &Panel, title: &str) -> (f32, bool) {
    let y = if panel.below { TAIL } else { 0. };
    let h = panel.height();
    let p = ui.painter();
    let r = rect(0., y, WIDTH, h);
    p.rect_filled(r, 0, DARK);
    p.rect_filled(r.shrink(2.), 0, BG);
    outline(p, r.shrink(2.), EDGE);
    let x = panel.tip.unwrap_or(WIDTH / 2.);
    let sign = if panel.below { -1. } else { 1. };
    let edge = if panel.below { y + 3. } else { y + h - 3. };
    let a = Pos2::new(x - 9., edge);
    let b = Pos2::new(x, edge + sign * 9.);
    let c = Pos2::new(x + 9., edge);
    p.add(Shape::convex_polygon(vec![a, b, c], BG, Stroke::NONE));
    p.line_segment([a, b], Stroke::new(2.0_f32, EDGE));
    p.line_segment([b, c], Stroke::new(2.0_f32, EDGE));
    let head = rect(11., y + 10., WIDTH - 57., 26.);
    text(p, head, title, 15., EDGE, Align::LEFT);
    let close = rect(WIDTH - 37., y + 10., 26., 26.);
    let resp = ui
        .interact(close, ui.id().with("close"), Sense::click())
        .on_hover_cursor(egui::CursorIcon::PointingHand);
    let color = if resp.hovered() { RED } else { MUTED };
    p.rect_filled(close, 0, Color32::from_rgb(30, 41, 59));
    outline(p, close, if resp.hovered() { RED } else { LINE });
    for i in -2..=2 {
        for s in [-1, 1] {
            p.rect_filled(
                Rect::from_center_size(
                    close.center() + Vec2::new(i as f32 * 2., (s * i) as f32 * 2.),
                    Vec2::splat(2.),
                ),
                0,
                color,
            );
        }
    }
    (
        y,
        resp.clicked() || ui.input(|i| i.key_pressed(Key::Escape)),
    )
}

#[derive(Clone, Copy, PartialEq)]
enum Kind {
    Normal,
    Primary,
    Danger,
    Disabled,
}
fn button(
    ui: &egui::Ui,
    r: Rect,
    label: &str,
    kind: Kind,
    icon: Option<Action>,
    detail: &str,
) -> bool {
    let resp = ui.interact(
        r,
        ui.id().with((r.left() as i32, r.top() as i32)),
        Sense::click(),
    );
    let enabled = kind != Kind::Disabled;
    let hover = resp.hovered() && enabled;
    let primary = kind == Kind::Primary;
    let danger = kind == Kind::Danger;
    let bg = if primary {
        if hover {
            Color32::from_rgb(125, 211, 252)
        } else {
            EDGE
        }
    } else if danger && hover {
        Color32::from_rgb(70, 30, 44)
    } else if hover {
        Color32::from_rgb(29, 55, 80)
    } else {
        Color32::from_rgb(26, 36, 56)
    };
    let fg = if primary {
        DARK
    } else if danger {
        RED
    } else if enabled {
        INK
    } else {
        MUTED
    };
    let p = ui.painter();
    p.rect_filled(r, 0, bg);
    p.rect_filled(
        rect(r.left() + 2., r.bottom() - 4., r.width() - 4., 2.),
        0,
        if primary {
            Color32::from_rgb(2, 132, 199)
        } else {
            DARK
        },
    );
    outline(
        p,
        r,
        if primary {
            Color32::from_rgb(186, 230, 253)
        } else if hover {
            if danger {
                RED
            } else {
                EDGE
            }
        } else {
            LINE
        },
    );
    // Keep a shared baseline even when a label has descenders (р, у, y).
    let caption = p.layout_no_wrap(label.to_owned(), font(14.), fg);
    let cap = p.layout_no_wrap("H".into(), font(14.), fg);
    let mut x = r.center().x - caption.mesh_bounds.center().x;
    if let Some(action) = icon {
        const ICON_AND_GAP: f32 = 14. + 9.;
        let icon_left = if action == Action::Trash {
            r.center().x - (ICON_AND_GAP + caption.mesh_bounds.width()) * 0.5
        } else {
            r.left() + 11.
        };
        x = icon_left + ICON_AND_GAP - caption.mesh_bounds.left();
        let pattern = match action {
            Action::Copy => [0x1f, 0x11, 0x7d, 0x45, 0x7d, 0x44, 0x7c],
            Action::Compress => [0x41, 0x22, 0x36, 0, 0x36, 0x22, 0x41],
            Action::Webp => [0x7f, 0x41, 0x51, 0x43, 0x67, 0x7f, 0x7f],
            Action::Trash => [0x1c, 0x7f, 0x22, 0x2a, 0x2a, 0x22, 0x3e],
            _ => [0; 7],
        };
        for (row, bits) in pattern.iter().enumerate() {
            for col in 0..7 {
                if bits & (64 >> col) != 0 {
                    p.rect_filled(
                        rect(
                            icon_left + col as f32 * 2.,
                            r.center().y - 7. + row as f32 * 2.,
                            2.,
                            2.,
                        ),
                        0,
                        if primary || danger { fg } else { EDGE },
                    );
                }
            }
        }
        text(
            p,
            r.shrink2(Vec2::new(11., 0.)),
            detail,
            12.,
            if primary { DARK } else { MUTED },
            Align::RIGHT,
        );
    }
    let origin = Pos2::new(x, r.center().y - cap.mesh_bounds.center().y);
    p.with_clip_rect(r)
        .galley(origin.round_to_pixels(p.pixels_per_point()), caption, fg);
    if enabled {
        resp.on_hover_cursor(egui::CursorIcon::PointingHand)
            .clicked()
    } else {
        false
    }
}

impl SettingsWindow {
    pub(super) fn draw_popup(&mut self, ui: &mut egui::Ui, l: Lang) {
        if self.popup.actions.is_empty() {
            self.reminder_panel(ui, l)
        } else if self.popup.files.is_some() {
            self.file_panel(ui, l)
        }
    }

    fn file_panel(&mut self, ui: &egui::Ui, l: Lang) {
        let mut chosen = self.popup.pick(ui);
        let panel = &self.popup;
        let menu = panel.files.as_ref().unwrap();
        let n = menu.paths.len();
        let name = if n == 1 {
            let s = menu.paths[0]
                .file_name()
                .unwrap_or_default()
                .to_string_lossy();
            if s.chars().count() > 33 {
                format!(
                    "{}…{}",
                    s.chars().take(21).collect::<String>(),
                    s.chars().skip(s.chars().count() - 10).collect::<String>()
                )
            } else {
                s.into_owned()
            }
        } else {
            files::count(l, n)
        };
        let (y, close) = frame(ui, panel, &name);
        let images = panel.actions.contains(&Action::Webp);
        let foot = y + panel.height() - 43.;
        let p = ui.painter();
        if images {
            text(
                p,
                rect(12., y + 156., 330., 24.),
                files::size(l),
                13.,
                MUTED,
                Align::LEFT,
            );
        }
        p.rect_filled(
            rect(11., foot - 9., 336., 2.),
            0,
            Color32::from_rgb(30, 41, 59),
        );
        let mut chip = 0;
        for (i, &action) in panel.actions.iter().enumerate() {
            let (r, label, detail, icon) = match action {
                Action::Copy => (rect(11., y + 45., 336., 32.), files::copy(l, n), "", true),
                Action::Compress => (
                    rect(11., y + 82., 336., 34.),
                    files::compress(l),
                    "JPEG 80% / WebP",
                    true,
                ),
                Action::Webp => (
                    rect(11., y + 121., 336., 34.),
                    files::webp(l),
                    files::lossless(l),
                    true,
                ),
                Action::Half | Action::Fit(_) => {
                    let label = match action {
                        Action::Half => "50%",
                        Action::Fit(800) => "800",
                        Action::Fit(1280) => "1280",
                        _ => "1920",
                    };
                    let r = rect(11. + 85. * chip as f32, y + 182., 81., 31.);
                    chip += 1;
                    (r, label, "", false)
                }
                Action::Trash => (rect(11., foot, 166., 32.), files::trash(l), "", true),
                Action::Cancel => (
                    if menu.trash {
                        rect(181., foot, 166., 32.)
                    } else {
                        rect(11., foot, 336., 32.)
                    },
                    files::cancel(l),
                    "",
                    false,
                ),
            };
            let kind = if panel.selected == Some(i) {
                Kind::Primary
            } else if action == Action::Trash {
                Kind::Danger
            } else {
                Kind::Normal
            };
            if button(ui, r, label, kind, icon.then_some(action), detail) {
                chosen = Some(action);
            }
        }
        if close {
            chosen = Some(Action::Cancel);
        }
        if let Some(action) = chosen {
            self.close_quick();
            if let Some(menu) = self.popup.files.take() {
                menu.execute(action);
            }
        }
    }

    fn reminder_panel(&mut self, ui: &mut egui::Ui, l: Lang) {
        let (y, close) = frame(
            ui,
            &self.popup,
            tr(l, "О чём напомнить?", "Remind me about…"),
        );
        if close {
            self.close_quick();
            return;
        }
        let now = Local::now();
        let input = ui.put(
            rect(11., y + 45., 336., 38.),
            egui::TextEdit::singleline(&mut self.personal.input)
                .id_salt("alarm-text")
                .char_limit(240)
                .font(egui::FontId::monospace(14.))
                .text_color(INK)
                .hint_text(tr(
                    l,
                    "Через 20 минут выключить духовку",
                    "In 20 minutes turn off the oven",
                ))
                .frame(
                    egui::Frame::NONE
                        .fill(DARK)
                        .stroke(Stroke::new(2.0_f32, LINE))
                        .inner_margin(8),
                )
                .vertical_align(Align::Center),
        );
        if std::mem::take(&mut self.personal.focus) {
            input.request_focus();
        }
        if input.has_focus() {
            outline(ui.painter(), input.rect, EDGE);
        }
        if input.changed() {
            self.personal.error = false;
            self.search.repaint = true;
        }
        let enter = input.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
        for (i, min) in personal::DELAYS.into_iter().enumerate() {
            let label = personal::delay_label(min, l);
            let kind = if self.personal.selected_delay == Some(min) {
                Kind::Primary
            } else {
                Kind::Normal
            };
            if button(
                ui,
                rect(11. + i as f32 * 68., y + 94., 64., 32.),
                &label,
                kind,
                None,
                "",
            ) {
                self.personal.set_delay(min, now);
                input.request_focus();
            }
        }
        let parsed = self.personal.parsed(now);
        let valid = parsed
            .as_ref()
            .is_some_and(|(ts, body)| *ts > now.timestamp() && !body.is_empty());
        let info = rect(12., y + 135., 330., 36.);
        if self.personal.error {
            text(
                ui.painter(),
                info,
                tr(l, "Ошибка сохранения", "Could not save"),
                14.,
                RED,
                Align::LEFT,
            );
        } else if let Some((ts, _)) = parsed.as_ref() {
            text(
                ui.painter(),
                info,
                &reminders::display(*ts),
                15.,
                INK,
                Align::LEFT,
            );
            if self.personal.preset.is_some()
                && button(
                    ui,
                    rect(247., y + 139., 100., 28.),
                    tr(l, "Сбросить", "Reset"),
                    Kind::Normal,
                    None,
                    "",
                )
            {
                self.personal.preset = None;
                self.personal.selected_delay = None;
                input.request_focus();
            }
        } else {
            text(
                ui.painter(),
                info,
                files::time_hint(l),
                13.,
                MUTED,
                Align::LEFT,
            );
        }
        ui.painter()
            .rect_filled(rect(11., y + 178., 336., 2.), 0, LINE);
        let create = button(
            ui,
            rect(11., y + 190., 136., 33.),
            tr(l, "Создать", "Create"),
            if valid { Kind::Primary } else { Kind::Disabled },
            None,
            "",
        );
        if valid && (enter || create) {
            let (ts, body) = parsed.unwrap();
            if reminders::update(|q| q.put(None, body, ts, now.timestamp())) {
                self.personal = Default::default();
                self.close_quick();
            } else {
                self.personal.error = true;
            }
        }
        if button(
            ui,
            rect(152., y + 190., 195., 33.),
            tr(l, "Все напоминания", "All reminders"),
            Kind::Normal,
            None,
            "",
        ) {
            self.close_quick();
            self.bus
                .send(AppEvent::OpenSettings(Some("reminders".into())));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn keeps_tail_and_panel_in_work_area() {
        let area = MonitorRect {
            x: -1920,
            y: 30,
            w: 1920,
            h: 1040,
        };
        for d in [1., 1.25, 1.5, 2.] {
            for cx in [-1918, -960, -2] {
                for (top, bottom, below) in [(31, 155, true), (905, 1045, false)] {
                    let mut panel = Panel::default();
                    let (x, y, w, h) = panel.layout((cx, top, bottom), area, d);
                    assert!(
                        x >= area.x
                            && y >= area.y
                            && x + w <= area.x + area.w
                            && y + h <= area.y + area.h
                    );
                    assert_eq!(panel.below, below);
                    assert!(if below { y >= bottom } else { y + h <= top });
                    assert!((18.0..=340.).contains(&panel.tip.unwrap()));
                }
            }
        }
    }

    #[test]
    #[cfg(windows)]
    fn file_popup_click_creates_webp() {
        let (bus, rx) = EventBus::new();
        let remote = RemoteServerHandle::start(bus.clone(), false, 0, String::new(), "Test".into());
        let dir = std::env::temp_dir().join(format!("pixel-pal-popup-{}", i18n::rand_u64()));
        std::fs::create_dir(&dir).unwrap();
        let source = dir.join("Проверка.png");
        std::fs::write(&source, include_bytes!("../../assets/skins.png")).unwrap();
        let menu = DropMenu {
            paths: vec![source.clone()],
            bus: bus.clone(),
            trash: true,
            lang: Lang::Ru,
        };
        open_or_focus(
            bus,
            Arc::new(Mutex::new(AppSettings::default())),
            Arc::new(AtomicBool::new(false)),
            Arc::new(AtomicBool::new(false)),
            remote,
            Default::default(),
            None,
            (700, 700, 780),
            Some("quick"),
            Some(menu),
        );
        assert!(popup_open());
        let hwnd = FILE_WIN.with_borrow_mut(|w| {
            let win = w.as_mut().unwrap();
            let pos = Pos2::new(84., 138. + if win.popup.below { TAIL } else { 0. });
            win.render_frame();
            for pressed in [true, false] {
                win.pending_events.push(Event::PointerMoved(pos));
                win.pending_events.push(Event::PointerButton {
                    pos,
                    button: PointerButton::Primary,
                    pressed,
                    modifiers: Modifiers::NONE,
                });
                win.render_frame();
            }
            assert!(win.popup.files.is_none());
            win.hwnd
        });
        unsafe {
            let _ = DestroyWindow(hwnd);
        }
        assert!(!popup_open());
        let event = rx.recv_timeout(std::time::Duration::from_secs(8)).unwrap();
        assert!(
            matches!(event, AppEvent::FileFeedback(_, true)),
            "{event:?}"
        );
        let copy = dir.join("Проверка-converted.webp");
        assert_eq!(
            image::image_dimensions(&copy).unwrap(),
            image::image_dimensions(&source).unwrap()
        );
        std::fs::remove_file(copy).unwrap();
        std::fs::remove_file(source).unwrap();
        std::fs::remove_dir(dir).unwrap();
    }
}
