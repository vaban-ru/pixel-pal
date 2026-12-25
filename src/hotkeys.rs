pub fn parse_hotkey(combo: &str) -> Option<(HOT_KEY_MODIFIERS, u32)> {
    let trimmed = combo.trim();
    if trimmed.is_empty() {
        return None;
    }
    let mut mods = MOD_NOREPEAT;
    let mut vk: Option<u32> = None;

    for raw in trimmed.split('+') {
        let tok = raw.trim().to_ascii_lowercase();
        match tok.as_str() {
            "ctrl" | "control" | "commandorcontrol" | "cmdorctrl" => mods |= MOD_CONTROL,
            "alt" | "option" => mods |= MOD_ALT,
            "shift" => mods |= MOD_SHIFT,
            "super" | "win" | "meta" | "cmd" => mods |= MOD_WIN,
            "printscreen" | "prtsc" | "snapshot" | "print" => vk = Some(0x2C),
            "insert" | "ins" => vk = Some(0x2D),
            "delete" | "del" => vk = Some(0x2E),
            "home" => vk = Some(0x24),
            "end" => vk = Some(0x23),
            "pageup" | "pgup" => vk = Some(0x21),
            "pagedown" | "pgdn" => vk = Some(0x22),
            "space" => vk = Some(0x20),
            "tab" => vk = Some(0x09),
            "enter" | "return" => vk = Some(0x0D),
            "backspace" => vk = Some(0x08),
            "pause" | "break" => vk = Some(0x13),
            "scrolllock" => vk = Some(0x91),
            "up" | "arrowup" => vk = Some(0x26),
            "down" | "arrowdown" => vk = Some(0x28),
            "left" | "arrowleft" => vk = Some(0x25),
            "right" | "arrowright" => vk = Some(0x27),
            "minus" => vk = Some(0xBD),
            "equal" => vk = Some(0xBB),
            "bracketleft" => vk = Some(0xDB),
            "bracketright" => vk = Some(0xDD),
            "backslash" => vk = Some(0xDC),
            "semicolon" => vk = Some(0xBA),
            "quote" => vk = Some(0xDE),
            "comma" => vk = Some(0xBC),
            "period" => vk = Some(0xBE),
            "slash" => vk = Some(0xBF),
            "backquote" => vk = Some(0xC0),
            s if s.starts_with("key") && s.len() == 4 => {
                let b = s.as_bytes()[3];
                if b.is_ascii_lowercase() {
                    vk = Some((b - b'a' + b'A') as u32);
                }
            }
            s if s.starts_with("digit") && s.len() == 6 => {
                let b = s.as_bytes()[5];
                if b.is_ascii_digit() {
                    vk = Some(b as u32);
                }
            }
            s if s.starts_with("numpad") && s.len() == 7 => {
                let b = s.as_bytes()[6];
                if b.is_ascii_digit() {
                    vk = Some(0x60 + (b - b'0') as u32);
                }
            }
            s if s.starts_with("num") && s.len() == 4 => {
                let b = s.as_bytes()[3];
                if b.is_ascii_digit() {
                    vk = Some(0x60 + (b - b'0') as u32);
                }
            }
            s if s.starts_with('f') && s.len() >= 2 && s.len() <= 3 => {
                if let Ok(n) = s[1..].parse::<u32>() {
                    if (1..=24).contains(&n) {
                        vk = Some(0x6F + n);
                    }
                }
            }
            s if s.len() == 1 => {
                let b = s.as_bytes()[0];
                if b.is_ascii_lowercase() {
                    vk = Some((b - b'a' + b'A') as u32);
                } else if b.is_ascii_digit() {
                    vk = Some(b as u32);
                } else {
                    match b {
                        b'-' => vk = Some(0xBD),
                        b'=' => vk = Some(0xBB),
                        b'[' => vk = Some(0xDB),
                        b']' => vk = Some(0xDD),
                        b'\\' => vk = Some(0xDC),
                        b';' => vk = Some(0xBA),
                        b'\'' => vk = Some(0xDE),
                        b',' => vk = Some(0xBC),
                        b'.' => vk = Some(0xBE),
                        b'/' => vk = Some(0xBF),
                        b'`' => vk = Some(0xC0),
                        _ => {}
                    }
                }
            }
            _ => {}
        }
    }

    vk.map(|v| (mods, v))
}

// The settings and companion HWNDs run on the same thread. Keep working
// shortcuts registered while another binding is being captured.
thread_local! {
    static BINDINGS: std::cell::RefCell<std::collections::BTreeMap<i32, String>> = Default::default();
}

pub const REMINDER_ALTERNATIVES: [&str; 3] = ["Ctrl+Alt+Shift+R", "Ctrl+Alt+Shift+M", "Ctrl+Shift+F9"];

pub fn registered(id: i32) -> bool {
    BINDINGS.with_borrow(|keys| keys.contains_key(&id))
}


#[cfg(windows)]
type ShortcutWindow = HWND;
#[cfg(target_os = "macos")]
type ShortcutWindow = ();
pub fn register_startup(hwnd: ShortcutWindow, s: &mut crate::storage::AppSettings) -> bool {
    let fallback = register_core(hwnd, s);
    for id in crate::clip_slots::MENU..=crate::clip_slots::LAST {
        let combo = s.clip_slots.get(id);
        if !combo.is_empty() { bind_shortcut(hwnd, id, combo); }
    }
    fallback
}

#[cfg(not(windows))]
fn is_prtsc_ll_fallback(_id: i32) -> bool {
    false
}

/// Bind configured shortcuts that another program held earlier. A key such as
/// PrintScreen can become free while Pixel Pal is already running.
pub fn retry_missing(hwnd: ShortcutWindow, s: &crate::storage::AppSettings) {
    let core = [
        (HOTKEY_ID_REGION, &s.screenshot_hotkey),
        (HOTKEY_ID_FULL, &s.screenshot_full_hotkey),
        (FINDER, &s.finder.hotkey),
        (REMINDER, &s.reminder_hotkey),
    ];
    let slots = (crate::clip_slots::MENU..=crate::clip_slots::LAST).map(|id| (id, s.clip_slots.get(id)));
    for (id, combo) in core.into_iter().map(|(id, combo)| (id, combo.as_str())).chain(slots) {
        if !combo.is_empty() && (!registered(id) || is_prtsc_ll_fallback(id)) {
            bind_shortcut(hwnd, id, combo);
        }
    }
}

fn register_core(hwnd: ShortcutWindow, s: &mut crate::storage::AppSettings) -> bool {
    bind_shortcut(hwnd, HOTKEY_ID_REGION, &s.screenshot_hotkey);
    bind_shortcut(hwnd, HOTKEY_ID_FULL, &s.screenshot_full_hotkey);
    bind_shortcut(hwnd, FINDER, &s.finder.hotkey);
    if !bind_shortcut(hwnd, REMINDER, &s.reminder_hotkey)
        && parse_hotkey(&s.reminder_hotkey) == parse_hotkey("Alt+Shift+R")
    {
        for alternative in REMINDER_ALTERNATIVES {
            if bind_shortcut(hwnd, REMINDER, alternative) {
                s.reminder_hotkey = alternative.into();
                return true;
            }
        }
    }
    false
}

