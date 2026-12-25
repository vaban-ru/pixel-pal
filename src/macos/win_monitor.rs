#[derive(Clone, Copy, Debug, Default)]
pub struct MonitorRect {
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct MonitorWorkArea {
    pub monitor: MonitorRect,
    pub work: MonitorRect,
}
use std::path::PathBuf;
extern "C" {
    fn pal_dark() -> bool;
    fn pal_eat(x: i32, y: i32, dx: i32, ms: u64);
    fn pal_trash(p: *const u8, n: usize) -> bool;
    fn pal_screen(x: i32, y: i32, out: *mut i32);
    fn pal_cursor(out: *mut i32);
    fn pal_idle() -> u64;
}
pub fn area(x: i32, y: i32) -> MonitorWorkArea {
    let mut v = [0; 8];
    unsafe { pal_screen(x, y, v.as_mut_ptr()) }
    let rect = |i: usize| MonitorRect {
        x: v[i],
        y: v[i + 1],
        w: v[i + 2],
        h: v[i + 3],
    };
    MonitorWorkArea {
        monitor: rect(0),
        work: rect(4),
    }
}
pub fn get_cursor_pos() -> (i32, i32) {
    let mut v = [0; 2];
    unsafe { pal_cursor(v.as_mut_ptr()) };
    (v[0], v[1])
}
pub fn get_idle_ms() -> u64 {
    unsafe { pal_idle() }
}
pub fn is_system_dark_mode() -> bool {
    unsafe { pal_dark() }
}
pub fn eat_cursor(x: i32, y: i32, dx: i32, ms: u64) {
    unsafe { pal_eat(x, y, dx, ms) }
}
pub fn activate_notification(
    id: &str,
    name: &str,
    launch_args: &str,
    _activation_type: &str,
) -> Result<bool, String> {
    let id_owned = id.to_string();
    let name_owned = name.to_string();
    let url = launch_args.trim().to_string();
    std::thread::spawn(move || {
        if url.starts_with("https://") || url.starts_with("http://") {
            let mut cmd = std::process::Command::new("/usr/bin/open");
            if !name_owned.trim().is_empty() {
                cmd.args(["-a", name_owned.trim()]);
            }
            cmd.arg(&url);
            if cmd.status().map(|s| s.success()).unwrap_or(false) {
                return;
            }
        }
        let _ = activate_notification_app(&id_owned, &name_owned);
    });
    Ok(true)
}

pub fn activate_notification_app(id: &str, name: &str) -> Result<bool, String> {
    let args = if id.is_empty() {
        ["-a", name]
    } else {
        ["-b", id]
    };
    std::process::Command::new("/usr/bin/open")
        .args(args)
        .status()
        .map(|s| s.success())
        .map_err(|e| e.to_string())
}
pub fn move_files_to_recycle_bin(paths: &[PathBuf]) -> Result<usize, String> {
    let mut count = 0;
    for path in paths {
        if !path.is_absolute() {
            continue;
        }
        if let Some(s) = path.to_str() {
            if unsafe { pal_trash(s.as_ptr(), s.len()) } {
                count += 1
            }
        }
    }
    if count == 0 {
        Err("Trash unavailable".into())
    } else {
        Ok(count)
    }
}
fn agent() -> Option<PathBuf> {
    Some(
        PathBuf::from(std::env::var_os("HOME")?)
            .join("Library/LaunchAgents/com.vaban.pixel-pal.plist"),
    )
}
pub fn get_autostart() -> bool {
    agent().is_some_and(|p| p.is_file())
}
pub fn set_autostart(enabled: bool) -> Result<(), String> {
    let path = agent().ok_or("HOME unavailable")?;
    if !enabled {
        if path.is_file() {
            std::fs::remove_file(path).map_err(|e| e.to_string())?
        }
        return Ok(());
    }
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let exe = exe
        .to_string_lossy()
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;");
    let plist = format!(
        r#"<?xml version="1.0" encoding="UTF-8"?><plist version="1.0"><dict>
 <key>Label</key><string>com.vaban.pixel-pal</string>
 <key>ProgramArguments</key><array><string>{exe}</string></array>
 <key>RunAtLoad</key><true/></dict></plist>"#
    );
    std::fs::create_dir_all(path.parent().unwrap())
        .and_then(|_| std::fs::write(path, plist))
        .map_err(|e| e.to_string())
}
pub fn open_windows_keyboard_settings() -> bool {
    std::process::Command::new("/usr/bin/open")
        .arg("x-apple.systempreferences:com.apple.Keyboard-Settings.extension")
        .spawn()
        .is_ok()
}
pub fn trim_process_memory() {}
pub fn set_windows_notification_sounds_suppressed(_suppress: bool) {}
pub fn restore_windows_notification_sounds_emergency() {}
pub fn emergency_restore_all_windows_overrides() {}
pub fn is_system_prtsc_disabled() -> bool {
    false
}
pub fn set_system_prtsc_disabled(_disable: bool) -> Result<(), String> {
    Ok(())
}
pub use area as get_monitor_work_area_for_point;
