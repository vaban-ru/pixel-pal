use crate::{
    d2d::{ColorF, D2dContext, LayeredSurface},
    skin_engine::{PixelStage, Rgba},
};
use serde::{Deserialize, Serialize};
use std::{
    collections::VecDeque,
    time::{Duration, Instant},
};
#[cfg(windows)]
use windows::{
    core::w,
    Win32::{
        Foundation::{HWND, POINT},
        Graphics::Gdi::{MonitorFromPoint, MONITOR_DEFAULTTONEAREST},
        UI::{
            HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI},
            Input::KeyboardAndMouse::GetAsyncKeyState,
            WindowsAndMessaging::*,
        },
    },
};
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Options {
    pub enabled: bool,
    pub sensitivity: u8,
    pub color: String,
    pub seconds: f32,
    pub reaction: bool,
    pub speech: bool,
    pub hotkey: String,
}
impl Default for Options {
    fn default() -> Self {
        Self {
            enabled: true,
            sensitivity: 1,
            color: String::new(),
            seconds: 1.8,
            reaction: true,
            speech: true,
            hotkey: String::new(),
        }
    }
}
#[derive(Default)]
pub struct Finder {
    samples: VecDeque<(Instant, i32, i32)>,
    moved: Option<Instant>,
    start: Option<Instant>,
    pub requested: bool,
    #[cfg(windows)]
    overlay: Option<(HWND, LayeredSurface)>,
    #[cfg(target_os = "macos")]
    overlay: Option<(i32, LayeredSurface)>,
    visible: bool,
}
fn shakes(points: &VecDeque<(Instant, i32, i32)>, scale: f32) -> bool {
    if points.len() < 6 {
        return false;
    }
    let axis = |x: bool| {
        let mut iter = points
            .iter()
            .map(|(_, a, b)| if x { *a as f32 } else { *b as f32 });
        let mut extreme = iter.next().unwrap();
        let mut dir = 0.;
        let mut turns = 0;
        let mut distance = 0.;
        for p in iter {
            let delta = p - extreme;
            if delta * dir > 0. {
                distance += delta.abs();
                extreme = p
            } else if delta.abs() >= 45. * scale {
                if dir != 0. {
                    turns += 1
                }
                dir = delta.signum();
                distance += delta.abs();
                extreme = p
            }
        }
        (distance, turns)
    };
    let x = axis(true);
    let y = axis(false);
    let (length, turns) = if x.0 >= y.0 { x } else { y };
    turns >= 4 && length >= 400. * scale
}
impl Finder {
    pub fn is_visible(&self) -> bool {
        self.visible
    }
    pub fn has_d2d_target(&self) -> bool {
        self.overlay.as_ref().is_some_and(|(_, s)| s.has_d2d_target())
    }
    pub fn release_d2d_target(&self) {
        if let Some((_, ref s)) = self.overlay {
            s.release_d2d_target();
        }
    }
    pub fn fast(&self) -> bool {
        self.visible || self.moved.is_some_and(|t| t.elapsed().as_millis() < 160)
    }
    pub fn hide(&mut self) {
        self.samples.clear();
        self.requested = false;
        #[cfg(target_os = "macos")]
        if let Some((h, _)) = self.overlay.take() {
            LayeredSurface::hide(h);
        }
        #[cfg(windows)]
        if let Some((h, _surf)) = self.overlay.take() {
            unsafe {
                let _ = ShowWindow(h, SW_HIDE);
                let _ = DestroyWindow(h);
            }
        }
        self.visible = false;
    }
    pub fn tick(
        &mut self,
        ctx: &D2dContext,
        o: &Options,
        accent: &str,
        p: (i32, i32),
        blocked: bool,
    ) -> bool {
        #[cfg(windows)]
        let pressed = !cfg!(test) && unsafe { [1, 2, 4, 5, 6].iter().any(|k| GetAsyncKeyState(*k) < 0) };
        #[cfg(target_os = "macos")]
        let pressed = unsafe { extern "C" {fn pal_mouse_pressed() -> bool;} pal_mouse_pressed() };
        if blocked || pressed {
            self.hide();
            return false;
        }
        let now = Instant::now();
        if o.enabled {
            self.samples
                .retain(|(t, _, _)| now.duration_since(*t).as_millis() <= 650);
            if let Some((_, x, y)) = self.samples.back() {
                if p != (*x, *y) {
                    self.moved = Some(now)
                }
            }
            self.samples.push_back((now, p.0, p.1));
        } else {
            self.samples.clear()
        }
        let request = std::mem::take(&mut self.requested);
        if !request && !self.visible && (!self.fast() || self.samples.len() < 6) {
            return false;
        }
        #[cfg(target_os = "macos")]
        let d = 1.0f32;
        #[cfg(windows)]
        let d = {
        let mut dx = 96;
        let mut dy = 96;
        unsafe {
            let mon = MonitorFromPoint(POINT { x: p.0, y: p.1 }, MONITOR_DEFAULTTONEAREST);
            let _ = GetDpiForMonitor(mon, MDT_EFFECTIVE_DPI, &mut dx, &mut dy);
        }
        (dx as f32 / 96.).clamp(0.75, 5.)
        };
        let trigger = self.start.is_none_or(|t| t.elapsed() >= Duration::from_secs(2))
            && (request || shakes(&self.samples, d * [1.35, 1., 0.72][o.sensitivity.min(2) as usize]));
        if trigger {
            self.start = Some(now);
            self.samples.clear()
        }
        if !trigger && !self.visible {
            return false;
        }
        let t = self.start.unwrap().elapsed().as_secs_f32() / o.seconds.clamp(0.6, 4.);
        if t >= 1. {
            self.hide();
            return false;
        }
        let c = (80. * d).ceil() as i32;
        if self.overlay.is_none() {
            #[cfg(target_os = "macos")]
            { self.overlay = LayeredSurface::new(ctx, c*2, c*2).ok().map(|s| (3,s)); }
            #[cfg(windows)]
            unsafe {
                if let Ok(s) = LayeredSurface::new(ctx, c * 2, c * 2) {
                    if let Ok(h) = CreateWindowExW(
                        WS_EX_LAYERED
                            | WS_EX_TRANSPARENT
                            | WS_EX_NOACTIVATE
                            | WS_EX_TOOLWINDOW
                            | WS_EX_TOPMOST,
                        w!("STATIC"),
                        w!(""),
                        WS_POPUP,
                        0,
                        0,
                        c * 2,
                        c * 2,
                        None,
                        None,
                        None,
                        None,
                    ) {
                        self.overlay = Some((h, s))
                    }
                }
            }
        }
        if let Some((h, s)) = &mut self.overlay {
            #[cfg(target_os = "macos")]
            let ok = s.resize_scaled(ctx, 2 * c, 2 * c, crate::macos::scale_at(p.0, p.1)).is_ok();
            #[cfg(windows)]
            let ok = s.resize_if_needed(ctx, 2 * c, 2 * c).is_ok();
            if !ok {
                self.hide();
                return false;
            }
            let col = o
                .color
                .is_ascii()
                .then(|| ColorF::from_hex(&o.color))
                .flatten()
                .or_else(|| ColorF::from_hex(accent))
                .unwrap_or(ColorF::rgb(80, 168, 235));
            let r = d * (55. + (t * 18.).sin() * 5.);
            let mid = c as f32;
            s.begin_draw();
            s.stroke_circle(mid, mid, r, 9. * d, ColorF::rgba(10, 12, 24, 205));
            s.stroke_circle(mid, mid, r, 5. * d, col);
            s.stroke_circle(mid, mid, r - 3. * d, d, ColorF::rgb(255, 255, 255));
            for i in 0..10 {
                let a = i as f32 * std::f32::consts::TAU / 10. + t;
                let offset = r + 10. * d;
                s.fill_rect(
                    mid + a.cos() * offset,
                    mid + a.sin() * offset,
                    3. * d,
                    3. * d,
                    col,
                )
            }
            #[cfg(target_os = "macos")]
            {
                s.present(*h, p.0-c, p.1-c, ((1.-t)*850./255.).min(1.), false);
                self.visible = true;
            }
            #[cfg(windows)]
            if s.present_layered(*h, p.0 - c, p.1 - c, ((1. - t) * 850.).min(255.) as u8)
                    .is_ok()
                && !self.visible {
                    unsafe {
                        let _ = ShowWindow(*h, SW_SHOWNOACTIVATE);
                    }
                    self.visible = true
                }
        }
        trigger
    }
}

impl Drop for Finder {
    fn drop(&mut self) {
        self.hide();
    }
}
pub fn prop(stage: &mut PixelStage, alarm: bool, left: bool, t: f32) {
    let icon: &[&str] = if alarm {
        &[
            ".kkk...kkk.",
            "krrrk.krrrk",
            "krkkkkkkkrk",
            ".kwwwwwwwk.",
            ".kwwwkwwwk.",
            ".kwwwkwwwk.",
            ".kwwwkkkwk.",
            ".kwwwwwwwk.",
            "..kkkkkkk..",
            "..k.....k..",
        ]
    } else {
        &[
            "...........y",
            "......kkk.y.",
            "kkkkkkrwk...",
            "krrrkrwwkyyy",
            "kkkkkkrwk...",
            "......kkk.y.",
            "...........y",
        ]
    };
    let dir = if left { -1 } else { 1 };
    let wobble = (t * 23.).sin();
    for (y, row) in icon.iter().enumerate() {
        for (x, c) in row.bytes().enumerate() {
            let color = match c {
                b'k' => Rgba(31, 32, 55, 255),
                b'w' => Rgba(255, 255, 230, 255),
                b'r' => Rgba(245, 99, 67, 255),
                b'y' => Rgba(255, 212, 59, 255),
                _ => continue,
            };
            stage.fill_rect(
                89 + dir * (18 + x as i32 * 3) + if alarm { (wobble * 3.) as i32 } else { 0 },
                85 + y as i32 * 3 + if alarm { 0 } else { (wobble * 2.) as i32 },
                3,
                3,
                color,
            )
        }
    }
}
#[test]
fn gesture() {
    let points =
        |a: &[i32], x: i32, y: i32| a.iter().map(|p| (Instant::now(), p * x - 1900, p * y)).collect();
    for (x, y) in [(0, 1), (1, 0), (1, 1)] {
        let p = points(&[0, 90, 0, 90, 0, 90], x, y);
        assert!(shakes(&p, 1.));
        assert!(!shakes(&p, 2.))
    }
    assert!(!shakes(&points(&[0, 200, 400, 600, 800, 1000], 1, 0), 1.));
    assert!(!shakes(&points(&[0, 10, 0, 10, 0, 10], 0, 1), 1.));
}

#[test]
#[cfg(windows)]
fn overlay_is_click_through_and_does_not_activate() {
    unsafe {
        let _ = windows::Win32::System::Com::CoInitializeEx(
            None,
            windows::Win32::System::Com::COINIT_APARTMENTTHREADED,
        );
        let ctx = D2dContext::new().unwrap();
        let mut finder = Finder::default();
        finder.requested = true;

        let options = Options::default();
        assert!(finder.tick(&ctx, &options, "#50a8eb", (-1200, 300), false));
        let hwnd = finder.overlay.as_ref().unwrap().0;
        assert!(finder.visible);
        let flags = GetWindowLongW(hwnd, GWL_EXSTYLE) as u32;
        for style in [WS_EX_NOACTIVATE, WS_EX_LAYERED, WS_EX_TRANSPARENT] {
            assert_ne!(flags & style.0, 0)
        }
        assert_ne!(GetForegroundWindow(), hwnd);

        finder.hide();
        assert!(finder.overlay.is_none());
        assert!(!IsWindowVisible(hwnd).as_bool());
    }
}
