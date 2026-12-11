use std::collections::HashSet;
use std::ffi::OsStr;
use std::os::windows::ffi::OsStrExt;
use std::path::PathBuf;
use std::sync::{LazyLock, Mutex};
use windows::core::{PCWSTR, PWSTR};
use windows::Win32::Foundation::{CloseHandle, BOOL, ERROR_NO_MORE_ITEMS, HWND, LPARAM, POINT, RECT};
use windows::Win32::Graphics::Gdi::{
    EnumDisplayMonitors, GetMonitorInfoW, MonitorFromPoint, MonitorFromWindow, HDC, HMONITOR,
    MONITORINFO, MONITOR_DEFAULTTONEAREST,
};
use windows::Win32::System::Registry::{
    RegCloseKey, RegCreateKeyW, RegDeleteValueW, RegEnumKeyExW, RegOpenKeyExW, RegQueryValueExW,
    RegSetValueExW, HKEY, HKEY_CURRENT_USER, KEY_ENUMERATE_SUB_KEYS, KEY_READ, KEY_WRITE,
    REG_DWORD, REG_SZ,
};
use windows::Win32::UI::Shell::{
    SHFileOperationW, SHQueryUserNotificationState, ShellExecuteW, FOF_ALLOWUNDO,
    FOF_NOCONFIRMATION, FOF_NOERRORUI, FOF_SILENT, FO_DELETE, QUNS_PRESENTATION_MODE,
    QUNS_RUNNING_D3D_FULL_SCREEN, SHFILEOPSTRUCTW,
};
use windows::Win32::System::SystemInformation::GetTickCount;
use windows::Win32::System::Threading::{
    AttachThreadInput, GetCurrentProcessId, GetCurrentThreadId, OpenProcess,
    QueryFullProcessImageNameW, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION,
};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetAsyncKeyState, GetLastInputInfo, LASTINPUTINFO,
};
use windows::Win32::UI::WindowsAndMessaging::{
    AllowSetForegroundWindow, BringWindowToTop, EnumWindows, GetCursorPos, GetForegroundWindow,
    GetWindow, GetWindowLongW, GetWindowTextW, GetWindowThreadProcessId, IsIconic,
    IsWindowVisible, SetCursorPos, SetForegroundWindow, ShowWindow, ASFW_ANY, GWL_EXSTYLE,
    GW_OWNER, SW_RESTORE, SW_SHOW, WS_EX_TOOLWINDOW,
};

pub fn get_cursor_pos() -> (i32, i32) {
    let mut pt = POINT { x: 0, y: 0 };
    unsafe {
        if GetCursorPos(&mut pt).is_ok() {
            (pt.x, pt.y)
        } else {
            (0, 0)
        }
    }
}

pub fn get_idle_ms() -> u64 {
    let mut info = LASTINPUTINFO {
        cbSize: std::mem::size_of::<LASTINPUTINFO>() as u32,
        dwTime: 0,
    };
    unsafe {
        if GetLastInputInfo(&mut info).as_bool() {
            let now = GetTickCount();
            now.wrapping_sub(info.dwTime) as u64
        } else {
            0
        }
    }
}

pub fn is_fullscreen_app_active() -> bool {
    unsafe {
        match SHQueryUserNotificationState() {
            Ok(state) => {
                state == QUNS_RUNNING_D3D_FULL_SCREEN || state == QUNS_PRESENTATION_MODE
            }
            Err(_) => false,
        }
    }
}

fn to_wide(s: &str) -> Vec<u16> {
    OsStr::new(s)
        .encode_wide()
        .chain(std::iter::once(0))
        .collect()
}

const RUN_SUBKEY: &str = "Software\\Microsoft\\Windows\\CurrentVersion\\Run";
const APP_REG_NAME: &str = "PixelPal";

pub fn get_autostart() -> bool {
    let subkey = to_wide(RUN_SUBKEY);
    let value_name = to_wide(APP_REG_NAME);
    let mut hkey = HKEY::default();
    unsafe {
        if RegOpenKeyExW(
            HKEY_CURRENT_USER,
            PCWSTR(subkey.as_ptr()),
            0,
            KEY_READ,
            &mut hkey,
        )
        .is_ok()
        {
            let exists = RegQueryValueExW(
                hkey,
                PCWSTR(value_name.as_ptr()),
                None,
                None,
                None,
                None,
            )
            .is_ok();
            let _ = RegCloseKey(hkey);
            exists
        } else {
            false
        }
    }
}

pub fn set_autostart(enabled: bool) -> Result<(), String> {
    let subkey = to_wide(RUN_SUBKEY);
    let value_name = to_wide(APP_REG_NAME);
    let mut hkey = HKEY::default();
    unsafe {
        RegOpenKeyExW(
            HKEY_CURRENT_USER,
            PCWSTR(subkey.as_ptr()),
            0,
            KEY_WRITE,
            &mut hkey,
        )
        .ok()
        .map_err(|e| format!("RegOpenKeyExW failed: {e}"))?;

        let result = if enabled {
            let exe = std::env::current_exe().map_err(|e| e.to_string())?;
            let quoted = format!("\"{}\"", exe.display());
            let wide_val = to_wide(&quoted);
            let bytes: &[u8] = std::slice::from_raw_parts(
                wide_val.as_ptr() as *const u8,
                wide_val.len() * 2,
            );
            RegSetValueExW(hkey, PCWSTR(value_name.as_ptr()), 0, REG_SZ, Some(bytes))
                .ok()
                .map_err(|e| format!("RegSetValueExW failed: {e}"))
        } else {
            let _ = RegDeleteValueW(hkey, PCWSTR(value_name.as_ptr()));
            Ok(())
        };

        let _ = RegCloseKey(hkey);
        result
    }
}

const PUSH_NOTIF_SUBKEY: &str = "Software\\Microsoft\\Windows\\CurrentVersion\\PushNotifications";
const TOAST_ENABLED_VAL: &str = "ToastEnabled";
const NOTIF_SETTINGS_SUBKEY: &str =
    "Software\\Microsoft\\Windows\\CurrentVersion\\Notifications\\Settings";
const SHOW_BANNER_VAL: &str = "ShowBanner";

// Tracks which app subkeys WE modified (previously had ShowBanner != 0 or unset)
// so we restore ONLY our changes cleanly on disable/exit.
static MODIFIED_BANNER_APPS: LazyLock<Mutex<HashSet<String>>> =
    LazyLock::new(|| Mutex::new(load_modified_banner_apps()));

fn modified_apps_path() -> Option<PathBuf> {
    let appdata = std::env::var_os("APPDATA")?;
    Some(
        PathBuf::from(appdata)
            .join("com.vaban.pixel-pal")
            .join("suppressed_banners.json"),
    )
}

fn load_modified_banner_apps() -> HashSet<String> {
    let Some(p) = modified_apps_path() else {
        return HashSet::new();
    };
    std::fs::read_to_string(p)
        .ok()
        .and_then(|s| serde_json::from_str::<HashSet<String>>(&s).ok())
        .unwrap_or_default()
}

fn save_modified_banner_apps(set: &HashSet<String>) {
    let Some(p) = modified_apps_path() else {
        return;
    };
    if let Some(parent) = p.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    if set.is_empty() {
        let _ = std::fs::remove_file(p);
    } else if let Ok(json) = serde_json::to_string(set) {
        let _ = std::fs::write(p, json);
    }
}

fn ensure_global_toast_enabled() {
    let subkey = to_wide(PUSH_NOTIF_SUBKEY);
    let value_name = to_wide(TOAST_ENABLED_VAL);
    let mut hkey = HKEY::default();
    unsafe {
        if RegCreateKeyW(HKEY_CURRENT_USER, PCWSTR(subkey.as_ptr()), &mut hkey).is_ok() {
            let val: u32 = 1;
            let bytes = val.to_le_bytes();
            let _ = RegSetValueExW(
                hkey,
                PCWSTR(value_name.as_ptr()),
                0,
                REG_DWORD,
                Some(&bytes),
            );
            let _ = RegCloseKey(hkey);
        }
    }
}

fn read_dword(hkey: HKEY, name: &str) -> Option<u32> {
    let wname = to_wide(name);
    let mut buf = [0u8; 4];
    let mut len: u32 = 4;
    let mut kind = REG_DWORD;
    unsafe {
        if RegQueryValueExW(
            hkey,
            PCWSTR(wname.as_ptr()),
            None,
            Some(&mut kind),
            Some(buf.as_mut_ptr()),
            Some(&mut len),
        )
        .is_ok()
            && len == 4
        {
            Some(u32::from_le_bytes(buf))
        } else {
            None
        }
    }
}

fn enumerate_notif_app_keys() -> Vec<String> {
    let subkey = to_wide(NOTIF_SETTINGS_SUBKEY);
    let mut hkey = HKEY::default();
    let mut result = Vec::new();
    unsafe {
        if RegOpenKeyExW(
            HKEY_CURRENT_USER,
            PCWSTR(subkey.as_ptr()),
            0,
            KEY_ENUMERATE_SUB_KEYS | KEY_READ,
            &mut hkey,
        )
        .is_err()
        {
            return result;
        }
        let mut idx = 0u32;
        loop {
            let mut name_buf = [0u16; 512];
            let mut name_len = name_buf.len() as u32;
            let status = RegEnumKeyExW(
                hkey,
                idx,
                windows::core::PWSTR(name_buf.as_mut_ptr()),
                &mut name_len,
                None,
                windows::core::PWSTR::null(),
                None,
                None,
            );
            if status == ERROR_NO_MORE_ITEMS {
                break;
            }
            if status.is_ok() && name_len > 0 {
                let s = String::from_utf16_lossy(&name_buf[..name_len as usize]);
                result.push(s);
            }
            idx += 1;
            if idx > 2000 {
                break;
            }
        }
        let _ = RegCloseKey(hkey);
    }
    result
}

fn suppress_single_app_banner(app_key: &str, modified: &mut HashSet<String>) {
    if app_key.is_empty() {
        return;
    }
    let full = format!("{NOTIF_SETTINGS_SUBKEY}\\{app_key}");
    let wfull = to_wide(&full);
    let wval = to_wide(SHOW_BANNER_VAL);
    let mut hkey = HKEY::default();
    unsafe {
        if RegCreateKeyW(HKEY_CURRENT_USER, PCWSTR(wfull.as_ptr()), &mut hkey).is_ok() {
            let existing = read_dword(hkey, SHOW_BANNER_VAL);
            if existing != Some(0) {
                let zero: u32 = 0;
                let bytes = zero.to_le_bytes();
                if RegSetValueExW(hkey, PCWSTR(wval.as_ptr()), 0, REG_DWORD, Some(&bytes)).is_ok() {
                    modified.insert(app_key.to_string());
                }
            }
            let _ = RegCloseKey(hkey);
        }
    }
}

fn restore_single_app_banner(app_key: &str) {
    let full = format!("{NOTIF_SETTINGS_SUBKEY}\\{app_key}");
    let wfull = to_wide(&full);
    let wval = to_wide(SHOW_BANNER_VAL);
    let mut hkey = HKEY::default();
    unsafe {
        if RegOpenKeyExW(
            HKEY_CURRENT_USER,
            PCWSTR(wfull.as_ptr()),
            0,
            KEY_WRITE,
            &mut hkey,
        )
        .is_ok()
        {
            // Removing ShowBanner restores Windows' default (banners shown)
            let _ = RegDeleteValueW(hkey, PCWSTR(wval.as_ptr()));
            let _ = RegCloseKey(hkey);
        }
    }
}

/// Suppress a newly seen app's banner dynamically if banner replacement is active.
pub fn suppress_app_banner_if_new(primary_id: &str) {
    let trimmed = primary_id.trim();
    if trimmed.is_empty() {
        return;
    }
    let mut modified = MODIFIED_BANNER_APPS.lock().unwrap();
    if modified.contains(trimmed) {
        return;
    }
    let prev_len = modified.len();
    suppress_single_app_banner(trimmed, &mut modified);
    if modified.len() != prev_len {
        save_modified_banner_apps(&modified);
    }
}

/// Suppress or restore Windows 11 native toast banners cleanly via per-app `ShowBanner = 0`.
/// Notifications still get written to wpndatabase.db so Pixel Pal renders them instead!
pub fn set_windows_toasts_suppressed(suppressed: bool) -> Result<(), String> {
    // Always keep global PushNotifications\ToastEnabled = 1 so wpndatabase.db keeps receiving notifications
    ensure_global_toast_enabled();

    let mut modified = MODIFIED_BANNER_APPS.lock().unwrap();
    if suppressed {
        let app_keys = enumerate_notif_app_keys();
        for app_key in app_keys {
            suppress_single_app_banner(&app_key, &mut modified);
        }
        save_modified_banner_apps(&modified);
    } else {
        for app_key in modified.drain() {
            restore_single_app_banner(&app_key);
        }
        save_modified_banner_apps(&modified);
    }
    Ok(())
}

fn push_unique_token(tokens: &mut Vec<String>, s: &str) {
    let norm = s.trim().to_lowercase();
    if norm.len() >= 2 && !tokens.iter().any(|t| t == &norm) {
        tokens.push(norm);
    }
}

fn build_app_match_tokens(primary_id: &str, app_name: &str) -> (Vec<String>, Vec<String>) {
    let mut exe_targets: Vec<String> = Vec::new();
    let mut loose_tokens: Vec<String> = Vec::new();

    let combined = format!("{} {}", primary_id, app_name).to_lowercase();

    const KNOWN_MAPPINGS: &[(&str, &[&str])] = &[
        ("telegram", &["telegram"]),
        ("discord", &["discord"]),
        ("chrome", &["chrome"]),
        ("msedge", &["msedge"]),
        ("firefox", &["firefox"]),
        ("slack", &["slack"]),
        ("whatsapp", &["whatsapp"]),
        ("teams", &["ms-teams", "teams"]),
        ("steam", &["steam", "steamwebhelper"]),
        ("spotify", &["spotify"]),
        ("antigravity", &["antigravity"]),
        ("cursor", &["cursor"]),
        ("vscode", &["code"]),
        ("visual studio code", &["code"]),
        ("screensketch", &["snippingtool", "screensketch"]),
        ("ножницы", &["snippingtool", "screensketch"]),
        ("lightshot", &["lightshot"]),
        ("powershell", &["windowsterminal", "powershell", "pwsh"]),
        ("outlook", &["olk", "outlook", "hxoutlook"]),
        ("windowscommunicationsapps", &["olk", "outlook", "hxoutlook"]),
        ("skydrive", &["onedrive"]),
        ("onedrive", &["onedrive"]),
        ("docker", &["docker desktop"]),
        ("battlenet", &["battle.net"]),
        ("ubisoft", &["upc"]),
        ("nvidia", &["nvidia app"]),
        ("nvapp", &["nvidia app"]),
        ("wemod", &["wemod"]),
        ("qbittorrent", &["qbittorrent"]),
        ("notion", &["notion"]),
        ("figma", &["figma"]),
        ("obsidian", &["obsidian"]),
    ];

    for (needle, exes) in KNOWN_MAPPINGS {
        if combined.contains(needle) {
            for e in *exes {
                push_unique_token(&mut exe_targets, e);
            }
        }
    }
    if combined.contains("edge") && !combined.contains("knowledge") {
        push_unique_token(&mut exe_targets, "msedge");
    }

    // If primary_id looks like a path ending in .exe, extract its stem
    let pid_trimmed = primary_id.trim();
    if pid_trimmed.to_lowercase().ends_with(".exe") {
        if let Some(file) = pid_trimmed.rsplit('\\').next() {
            let stem = file.trim_end_matches(".exe").trim_end_matches(".EXE");
            push_unique_token(&mut exe_targets, stem);
        }
    }

    // Extract meaningful tokens from primary_id (ignoring generic prefixes/hashes)
    if !pid_trimmed.is_empty()
        && !pid_trimmed
            .to_lowercase()
            .contains("notifyicongeneratedaumid")
    {
        let before_bang = pid_trimmed.split('!').next().unwrap_or(pid_trimmed);
        let after_bang = pid_trimmed.split('!').nth(1).unwrap_or("");
        let before_underscore = before_bang.split('_').next().unwrap_or(before_bang);
        for part in [after_bang, before_underscore] {
            for seg in part.split(['.', '\\', '/']) {
                let low = seg.trim().to_lowercase();
                if low.len() >= 3
                    && !matches!(
                        low.as_str(),
                        "com"
                            | "org"
                            | "net"
                            | "app"
                            | "exe"
                            | "desktop"
                            | "client"
                            | "electron"
                            | "squirrel"
                            | "microsoft"
                            | "windows"
                            | "mainprocess"
                            | "beta"
                            | "stable"
                    )
                {
                    push_unique_token(&mut loose_tokens, &low);
                }
            }
        }
    }

    // Add clean display app_name if it isn't generic
    let name_low = app_name.trim().to_lowercase();
    if name_low.len() >= 3 && !matches!(name_low.as_str(), "windows" | "система" | "system") {
        push_unique_token(&mut loose_tokens, &name_low);
    }

    (exe_targets, loose_tokens)
}

fn query_process_image(pid: u32) -> Option<(String, String)> {
    unsafe {
        let handle = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
        let mut buf = [0u16; 1024];
        let mut size = buf.len() as u32;
        let ok = QueryFullProcessImageNameW(
            handle,
            PROCESS_NAME_WIN32,
            PWSTR(buf.as_mut_ptr()),
            &mut size,
        )
        .is_ok();
        let _ = CloseHandle(handle);
        if !ok || size == 0 {
            return None;
        }
        let full = String::from_utf16_lossy(&buf[..size as usize]).to_lowercase();
        let stem = full
            .rsplit('\\')
            .next()
            .unwrap_or(&full)
            .trim_end_matches(".exe")
            .to_string();
        Some((stem, full))
    }
}

fn get_window_title_lower(hwnd: HWND) -> String {
    let mut buf = [0u16; 256];
    let len = unsafe { GetWindowTextW(hwnd, &mut buf) };
    if len <= 0 {
        String::new()
    } else {
        String::from_utf16_lossy(&buf[..len as usize]).to_lowercase()
    }
}

struct EnumSearchCtx {
    self_pid: u32,
    exe_targets: Vec<String>,
    loose_tokens: Vec<String>,
    best_hwnd: Option<HWND>,
    best_score: i32,
}

unsafe extern "system" fn enum_windows_match_proc(hwnd: HWND, lparam: LPARAM) -> BOOL {
    let ctx = &mut *(lparam.0 as *mut EnumSearchCtx);
    if !IsWindowVisible(hwnd).as_bool() {
        return BOOL(1);
    }
    let ex_style = GetWindowLongW(hwnd, GWL_EXSTYLE) as u32;
    if (ex_style & WS_EX_TOOLWINDOW.0) != 0 {
        return BOOL(1);
    }

    let mut pid: u32 = 0;
    GetWindowThreadProcessId(hwnd, Some(&mut pid));
    if pid == 0 || pid == ctx.self_pid {
        return BOOL(1);
    }

    let Some((exe_stem, exe_path)) = query_process_image(pid) else {
        return BOOL(1);
    };
    let title = get_window_title_lower(hwnd);
    let has_owner = GetWindow(hwnd, GW_OWNER)
        .map(|h| !h.0.is_null())
        .unwrap_or(false);
    if has_owner && title.is_empty() {
        return BOOL(1);
    }

    let mut score = 0i32;

    for target in &ctx.exe_targets {
        if exe_stem == *target {
            score = score.max(120);
        } else if target.len() >= 4 && exe_stem.contains(target.as_str()) {
            score = score.max(95);
        } else if target.len() >= 4 && exe_path.contains(target.as_str()) {
            score = score.max(75);
        }
    }

    for tok in &ctx.loose_tokens {
        if exe_stem == *tok {
            score = score.max(110);
        } else if tok.len() >= 4 && exe_stem.contains(tok.as_str()) {
            score = score.max(85);
        } else if tok.len() >= 4 && exe_path.contains(tok.as_str()) {
            score = score.max(65);
        } else if tok.len() >= 4 && !title.is_empty() && title.contains(tok.as_str()) {
            // Useful for UWP windows hosted in ApplicationFrameHost.exe
            score = score.max(55);
        }
    }

    if score > 0 {
        if !title.is_empty() {
            score += 12;
        }
        if !has_owner {
            score += 10;
        }
        if !IsIconic(hwnd).as_bool() {
            score += 4;
        }
        if score > ctx.best_score {
            ctx.best_score = score;
            ctx.best_hwnd = Some(hwnd);
        }
    }

    BOOL(1)
}

fn force_focus_window(hwnd: HWND) {
    unsafe {
        if IsIconic(hwnd).as_bool() {
            let _ = ShowWindow(hwnd, SW_RESTORE);
        } else {
            let _ = ShowWindow(hwnd, SW_SHOW);
        }

        let fg = GetForegroundWindow();
        let fg_tid = if !fg.0.is_null() {
            GetWindowThreadProcessId(fg, None)
        } else {
            0
        };
        let cur_tid = GetCurrentThreadId();
        let attached = fg_tid != 0 && fg_tid != cur_tid && AttachThreadInput(cur_tid, fg_tid, true).as_bool();

        let _ = AllowSetForegroundWindow(ASFW_ANY);
        let _ = BringWindowToTop(hwnd);
        let _ = SetForegroundWindow(hwnd);

        if attached {
            let _ = AttachThreadInput(cur_tid, fg_tid, false);
        }
    }
}

fn can_activate_via_apps_folder(primary_id: &str) -> bool {
    let trimmed = primary_id.trim();
    if trimmed.is_empty() {
        return false;
    }
    let low = trimmed.to_lowercase();
    if low.contains("notifyicongeneratedaumid")
        || low.starts_with("windows.systemtoast")
        || low.starts_with("windows.actioncenter")
        || low.starts_with("windows.system.")
        || low.starts_with("microsoft.windows.inputswitch")
    {
        return false;
    }
    true
}

/// Bring the application that sent a Windows notification to the foreground.
/// Tier 1: find an existing top-level window (including taskbar-minimized) and focus it directly.
/// Tier 2: fall back to `shell:AppsFolder\<primary_id>` (restores tray-minimized or UWP/MSIX apps).
pub fn activate_notification_app(primary_id: &str, app_name: &str) -> Result<bool, String> {
    let (exe_targets, loose_tokens) = build_app_match_tokens(primary_id, app_name);

    if !exe_targets.is_empty() || !loose_tokens.is_empty() {
        let mut ctx = EnumSearchCtx {
            self_pid: unsafe { GetCurrentProcessId() },
            exe_targets,
            loose_tokens,
            best_hwnd: None,
            best_score: 0,
        };
        unsafe {
            let _ = EnumWindows(
                Some(enum_windows_match_proc),
                LPARAM(&mut ctx as *mut EnumSearchCtx as isize),
            );
        }
        if let Some(hwnd) = ctx.best_hwnd {
            force_focus_window(hwnd);
            return Ok(true);
        }
    }

    if can_activate_via_apps_folder(primary_id) {
        let verb = to_wide("open");
        let target = to_wide(&format!("shell:AppsFolder\\{}", primary_id.trim()));
        let res = unsafe {
            ShellExecuteW(
                HWND::default(),
                PCWSTR(verb.as_ptr()),
                PCWSTR(target.as_ptr()),
                PCWSTR::null(),
                PCWSTR::null(),
                SW_SHOW,
            )
        };
        if (res.0 as isize) > 32 {
            return Ok(true);
        }
    }

    Ok(false)
}

/// Playful easter-egg punishment: pulls the cursor into the pet's mouth briefly,
/// releasing immediately if Esc is pressed, then spits it back out.
pub fn eat_cursor(mouth_x: i32, mouth_y: i32, spit_dx: i32, duration_ms: u64) {
    let clamped_ms = duration_ms.clamp(1000, 4000);
    std::thread::spawn(move || {
        let start = std::time::Instant::now();
        let dur = std::time::Duration::from_millis(clamped_ms);
        let mut escaped = false;
        while start.elapsed() < dur {
            unsafe {
                if (GetAsyncKeyState(0x1B) as u16 & 0x8000) != 0 {
                    escaped = true;
                    break;
                }
                let _ = SetCursorPos(mouth_x, mouth_y);
            }
            std::thread::sleep(std::time::Duration::from_millis(16));
        }
        if !escaped {
            unsafe {
                let _ = SetCursorPos(mouth_x + spit_dx, mouth_y - 24);
            }
        }
    });
}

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

fn rect_to_mr(r: RECT) -> MonitorRect {
    MonitorRect {
        x: r.left,
        y: r.top,
        w: (r.right - r.left).max(1),
        h: (r.bottom - r.top).max(1),
    }
}

pub fn get_monitor_work_area_for_hwnd(hwnd: HWND) -> MonitorWorkArea {
    unsafe {
        let hmon = MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST);
        get_monitor_work_area_from_hmon(hmon)
    }
}

pub fn get_monitor_work_area_for_point(x: i32, y: i32) -> MonitorWorkArea {
    unsafe {
        let hmon = MonitorFromPoint(POINT { x, y }, MONITOR_DEFAULTTONEAREST);
        get_monitor_work_area_from_hmon(hmon)
    }
}

unsafe fn get_monitor_work_area_from_hmon(hmon: HMONITOR) -> MonitorWorkArea {
    let mut info = MONITORINFO {
        cbSize: std::mem::size_of::<MONITORINFO>() as u32,
        ..Default::default()
    };
    if GetMonitorInfoW(hmon, &mut info).as_bool() {
        MonitorWorkArea {
            monitor: rect_to_mr(info.rcMonitor),
            work: rect_to_mr(info.rcWork),
        }
    } else {
        let fallback = MonitorRect {
            x: 0,
            y: 0,
            w: 1920,
            h: 1080,
        };
        MonitorWorkArea {
            monitor: fallback,
            work: MonitorRect {
                x: 0,
                y: 0,
                w: 1920,
                h: 1040,
            },
        }
    }
}

unsafe extern "system" fn enum_monitors_proc(
    _hmon: HMONITOR,
    _hdc: HDC,
    lprect: *mut RECT,
    lparam: LPARAM,
) -> BOOL {
    if !lprect.is_null() {
        let list = &mut *(lparam.0 as *mut Vec<MonitorRect>);
        list.push(rect_to_mr(*lprect));
    }
    BOOL(1)
}

pub fn enumerate_monitors() -> Vec<MonitorRect> {
    let mut out = Vec::new();
    unsafe {
        let _ = EnumDisplayMonitors(
            HDC::default(),
            None,
            Some(enum_monitors_proc),
            LPARAM(&mut out as *mut Vec<MonitorRect> as isize),
        );
    }
    out
}

pub fn move_files_to_recycle_bin(paths: &[PathBuf]) -> Result<usize, String> {
    if paths.is_empty() {
        return Ok(0);
    }
    let mut wide_list: Vec<u16> = Vec::new();
    let mut count = 0usize;
    for p in paths {
        if !p.exists() {
            continue;
        }
        wide_list.extend(p.as_os_str().encode_wide());
        wide_list.push(0);
        count += 1;
    }
    if count == 0 {
        return Ok(0);
    }
    wide_list.push(0);

    let mut op = SHFILEOPSTRUCTW {
        hwnd: HWND::default(),
        wFunc: FO_DELETE,
        pFrom: PCWSTR(wide_list.as_ptr()),
        pTo: PCWSTR::null(),
        fFlags: (FOF_ALLOWUNDO | FOF_NOCONFIRMATION | FOF_SILENT | FOF_NOERRORUI).0 as u16,
        fAnyOperationsAborted: false.into(),
        hNameMappings: std::ptr::null_mut(),
        lpszProgressTitle: PCWSTR::null(),
    };
    let res = unsafe { SHFileOperationW(&mut op) };
    if res != 0 {
        return Err(format!("SHFileOperationW failed with code {res}"));
    }
    Ok(count)
}

pub fn is_system_dark_mode() -> bool {
    let subkey = to_wide("Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize");
    let mut hkey = HKEY::default();
    unsafe {
        if RegOpenKeyExW(
            HKEY_CURRENT_USER,
            PCWSTR(subkey.as_ptr()),
            0,
            KEY_READ,
            &mut hkey,
        )
        .is_ok()
        {
            let val = read_dword(hkey, "AppsUseLightTheme");
            let _ = RegCloseKey(hkey);
            return val.map(|v| v == 0).unwrap_or(true);
        }
    }
    true
}
