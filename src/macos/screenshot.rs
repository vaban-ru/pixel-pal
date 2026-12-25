use crate::events::EventBus;
use crate::{i18n::Lang, win_monitor::MonitorRect};
include!("../capture.rs");

thread_local! {static PENDING:std::cell::RefCell<Option<(EventBus,Lang,bool)>>=const{std::cell::RefCell::new(None)};}
pub fn capture(bus: EventBus, lang: Lang, full: bool, hide_companion: bool) {
    if crate::screenshot_ui::is_open() {
        return;
    }
    if PENDING.with_borrow_mut(|s| {
        if s.is_some() {
            false
        } else {
            *s = Some((bus, lang, full));
            true
        }
    }) {
        unsafe {
            extern "C" {
                fn pal_capture(hide_app: bool);
            }
            pal_capture(hide_companion)
        }
    }
}
#[no_mangle]
extern "C" fn rust_capture(
    pixels: *const u8,
    width: i32,
    height: i32,
    d: f32,
    cursor_x: i32,
    cursor_y: i32,
    rects: *const [i32; 4],
    count: usize,
) {
    let Some((bus, lang, full)) = PENDING.with_borrow_mut(Option::take) else {
        return;
    };
    if pixels.is_null() || width <= 0 || height <= 0 || rects.is_null() || count == 0 {
        bus.send(crate::events::AppEvent::CaptureFailed);
        return;
    }
    let bgra = unsafe { std::slice::from_raw_parts(pixels, width as usize * height as usize * 4) }
        .to_vec();
    let capture = ScreenCapture {
        vx: 0,
        vy: 0,
        width,
        height,
        bgra,
        monitors: unsafe { std::slice::from_raw_parts(rects, count) }
            .iter()
            .map(|&[x, y, w, h]| MonitorRect { x, y, w, h })
            .collect(),
        cursor_x,
        cursor_y,
    };
    if crate::screenshot_ui::open_editor(bus, lang, capture, full, d).is_err() {
        unsafe {
            extern "C" {
                fn pal_editor_close();
            }
            pal_editor_close()
        }
    }
}
pub const REMINDER: i32 = 1003;
pub const FINDER: i32 = 1004;
pub const HOTKEY_ID_REGION: i32 = 1001;
pub const HOTKEY_ID_FULL: i32 = 1002;
#[allow(non_camel_case_types)]
type HOT_KEY_MODIFIERS = u32;
const MOD_NOREPEAT: u32 = 0;
const MOD_CONTROL: u32 = 4096;
const MOD_ALT: u32 = 2048;
const MOD_SHIFT: u32 = 512;
const MOD_WIN: u32 = 256;
include!("../hotkeys.rs");
pub fn bind_shortcut(_: (), id: i32, combo: &str) -> bool {
    extern "C" {
        fn pal_bind(id: i32, mods: u32, vk: u32) -> bool;
    }
    let binding = if combo.is_empty() {
        Some((0, 0))
    } else {
        parse_hotkey(combo)
    };
    let Some((mods, vk)) = binding else {
        return false;
    };
    BINDINGS.with_borrow_mut(|map| {
        if map.get(&id).and_then(|s| parse_hotkey(s)) == binding {
            return true;
        }
        if map.values().any(|s| parse_hotkey(s) == binding) || !unsafe { pal_bind(id, mods, vk) } {
            return false;
        }
        if combo.is_empty() {
            map.remove(&id);
        } else {
            map.insert(id, combo.to_owned());
        }
        true
    })
}
