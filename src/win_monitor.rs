use std::collections::{HashMap, HashSet};
use std::ffi::OsStr;
use std::os::windows::ffi::OsStrExt;
use std::path::{Path, PathBuf};
use std::sync::{LazyLock, Mutex, OnceLock, TryLockError};
use std::time::{Duration, Instant};
use windows::core::{w, GUID, PCWSTR, PWSTR};
use windows::Win32::Foundation::{
    CloseHandle, BOOL, ERROR_FILE_NOT_FOUND, ERROR_NO_MORE_ITEMS, HWND, LPARAM, POINT, RECT,
    WPARAM,
};
use windows::Win32::Graphics::Gdi::{
    EnumDisplayMonitors, GetMonitorInfoW, MonitorFromPoint, MonitorFromWindow, HDC, HMONITOR,
    MONITORINFO, MONITOR_DEFAULTTONEAREST,
};
use windows::Win32::System::Com::{
    CLSIDFromString, CoCreateInstance, CoInitializeEx, CoTaskMemFree, CoUninitialize,
    CLSCTX_INPROC_SERVER, CLSCTX_LOCAL_SERVER, COINIT_APARTMENTTHREADED,
};
use windows::Win32::System::Memory::{GetProcessHeap, HeapCompact, HEAP_FLAGS};
use windows::Win32::System::Registry::{
    RegCloseKey, RegCreateKeyW, RegDeleteValueW, RegEnumKeyExW, RegOpenKeyExW, RegQueryValueExW,
    RegSetValueExW, HKEY, HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, KEY_ENUMERATE_SUB_KEYS, KEY_READ,
    KEY_WRITE, REG_DWORD, REG_EXPAND_SZ, REG_SZ, REG_VALUE_TYPE,
};
use windows::Win32::UI::Notifications::INotificationActivationCallback;
use windows::Win32::UI::Shell::PropertiesSystem::PROPERTYKEY;
use windows::Win32::UI::Shell::{
    ApplicationActivationManager, IApplicationActivationManager, IShellItem2,
    SHCreateItemFromParsingName, SHFileOperationW, SHQueryUserNotificationState, ShellExecuteW,
    AO_NONE, FOF_ALLOWUNDO, FOF_NOCONFIRMATION, FOF_NOERRORUI, FOF_SILENT, FO_DELETE,
    QUNS_PRESENTATION_MODE, QUNS_RUNNING_D3D_FULL_SCREEN, SHFILEOPSTRUCTW,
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
    IsWindowVisible, SendMessageTimeoutW, SetCursorPos, SetForegroundWindow, ShowWindow, ASFW_ANY,
    GWL_EXSTYLE, GW_OWNER, HWND_BROADCAST, SMTO_ABORTIFHUNG, SW_RESTORE, SW_SHOW, WM_SETTINGCHANGE,
    WS_EX_TOOLWINDOW,
};

/// Compacts the process heap after large transient allocations (e.g. closing Settings/Skin Studio,
/// Screenshot Editor, or disabling System Monitor) without forcibly evicting resident working set pages.
pub fn trim_process_memory() {
    unsafe {
        if let Ok(heap) = GetProcessHeap() {
            let _ = HeapCompact(heap, HEAP_FLAGS(0));
        }
    }
}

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
    crate::storage::data_dir()
        .ok()
        .map(|d| d.join("suppressed_banners.json"))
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

fn write_file_atomic(path: &Path, content: &str) -> Result<(), String> {
    crate::storage::write_bytes_atomic(path, content.as_bytes())
}

fn save_modified_banner_apps(set: &HashSet<String>) {
    let Some(p) = modified_apps_path() else {
        return;
    };
    if set.is_empty() {
        let _ = std::fs::remove_file(p);
    } else if let Ok(json) = serde_json::to_string(set) {
        let _ = write_file_atomic(&p, &json);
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
            && kind == REG_DWORD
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
    let mut modified = MODIFIED_BANNER_APPS
        .lock()
        .unwrap_or_else(|e| e.into_inner());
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

    let mut modified = MODIFIED_BANNER_APPS
        .lock()
        .unwrap_or_else(|e| e.into_inner());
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

fn restore_windows_toasts_emergency() {
    ensure_global_toast_enabled();
    let mut modified = match MODIFIED_BANNER_APPS.try_lock() {
        Ok(g) => g,
        Err(TryLockError::Poisoned(p)) => p.into_inner(),
        Err(TryLockError::WouldBlock) => return,
    };
    for app_key in modified.drain() {
        restore_single_app_banner(&app_key);
    }
    save_modified_banner_apps(&modified);
}

const NOTIF_SOUND_ALLOW_VAL: &str = "NOC_GLOBAL_SETTING_ALLOW_NOTIFICATION_SOUND";
const NOTIF_SOUND_EVENTS: &[&str] = &[
    "Notification.Default",
    "Notification.IM",
    "Notification.Mail",
    "Notification.SMS",
    "Notification.Reminder",
];

#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize)]
pub struct RegStringEntry {
    pub value: String,
    #[serde(default)]
    pub expand_sz: bool,
}

impl<'de> serde::Deserialize<'de> for RegStringEntry {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        #[derive(serde::Deserialize)]
        #[serde(untagged)]
        enum RawRegStringEntry {
            Legacy(String),
            Typed {
                value: String,
                #[serde(default, alias = "expandSz")]
                expand_sz: bool,
            },
        }
        match RawRegStringEntry::deserialize(deserializer)? {
            RawRegStringEntry::Legacy(value) => {
                let expand_sz = value.contains('%');
                Ok(Self { value, expand_sz })
            }
            RawRegStringEntry::Typed { value, expand_sz } => Ok(Self { value, expand_sz }),
        }
    }
}

#[derive(Clone, Debug, Default, serde::Serialize, serde::Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
struct SuppressedNotifSoundsBackup {
    global_allow_sound: Option<u32>,
    scheme_sounds: HashMap<String, Option<RegStringEntry>>,
}

static NOTIF_SOUNDS_LOCK: Mutex<()> = Mutex::new(());

fn suppressed_notif_sounds_path() -> Option<PathBuf> {
    crate::storage::data_dir()
        .ok()
        .map(|d| d.join("suppressed_notif_sounds.json"))
}

fn read_reg_string_exact(
    root: HKEY,
    subkey: &str,
    value_name: Option<&str>,
) -> Result<Option<RegStringEntry>, String> {
    let sub_w = to_wide(subkey);
    let val_w = value_name.map(to_wide);
    let val_ptr = val_w
        .as_ref()
        .map(|v| PCWSTR(v.as_ptr()))
        .unwrap_or(PCWSTR::null());
    let mut hkey = HKEY::default();
    unsafe {
        let open_err = RegOpenKeyExW(root, PCWSTR(sub_w.as_ptr()), 0, KEY_READ, &mut hkey);
        if open_err == ERROR_FILE_NOT_FOUND {
            return Ok(None);
        }
        open_err
            .ok()
            .map_err(|e| format!("RegOpenKeyExW failed: {e}"))?;

        let mut cb: u32 = 0;
        let mut reg_type = REG_VALUE_TYPE(0);
        let query_len =
            RegQueryValueExW(hkey, val_ptr, None, Some(&mut reg_type), None, Some(&mut cb));
        if query_len == ERROR_FILE_NOT_FOUND {
            let _ = RegCloseKey(hkey);
            return Ok(None);
        }
        if let Err(e) = query_len.ok() {
            let _ = RegCloseKey(hkey);
            return Err(format!("RegQueryValueExW length failed: {e}"));
        }
        if (reg_type != REG_SZ && reg_type != REG_EXPAND_SZ) || !cb.is_multiple_of(2) || cb > 8192 {
            let _ = RegCloseKey(hkey);
            return Err(format!(
                "Unexpected registry string type {:?} or byte length {cb}",
                reg_type.0
            ));
        }
        if cb == 0 {
            let _ = RegCloseKey(hkey);
            return Ok(Some(RegStringEntry {
                value: String::new(),
                expand_sz: reg_type == REG_EXPAND_SZ,
            }));
        }
        let mut buf = vec![0u16; (cb / 2) as usize];
        let mut reg_type2 = REG_VALUE_TYPE(0);
        let read_res = RegQueryValueExW(
            hkey,
            val_ptr,
            None,
            Some(&mut reg_type2),
            Some(buf.as_mut_ptr() as *mut u8),
            Some(&mut cb),
        );
        let _ = RegCloseKey(hkey);
        read_res
            .ok()
            .map_err(|e| format!("RegQueryValueExW read failed: {e}"))?;
        if (reg_type2 != REG_SZ && reg_type2 != REG_EXPAND_SZ) || !cb.is_multiple_of(2) {
            return Err(format!(
                "Unexpected registry string type {:?} or byte length {cb}",
                reg_type2.0
            ));
        }
        let valid_units = ((cb / 2) as usize).min(buf.len());
        let slice = &buf[..valid_units];
        let len = slice.iter().position(|&c| c == 0).unwrap_or(slice.len());
        Ok(Some(RegStringEntry {
            value: String::from_utf16_lossy(&slice[..len]),
            expand_sz: reg_type2 == REG_EXPAND_SZ,
        }))
    }
}

fn write_reg_string_typed(
    root: HKEY,
    subkey: &str,
    value_name: Option<&str>,
    entry: &RegStringEntry,
) -> Result<(), String> {
    let sub_w = to_wide(subkey);
    let val_w = value_name.map(to_wide);
    let val_ptr = val_w
        .as_ref()
        .map(|v| PCWSTR(v.as_ptr()))
        .unwrap_or(PCWSTR::null());
    let wide_data = to_wide(&entry.value);
    let reg_type = if entry.expand_sz {
        REG_EXPAND_SZ
    } else {
        REG_SZ
    };
    let mut hkey = HKEY::default();
    unsafe {
        RegCreateKeyW(root, PCWSTR(sub_w.as_ptr()), &mut hkey)
            .ok()
            .map_err(|e| format!("RegCreateKeyW failed: {e}"))?;
        let bytes = std::slice::from_raw_parts(
            wide_data.as_ptr() as *const u8,
            wide_data.len() * 2,
        );
        let res = RegSetValueExW(hkey, val_ptr, 0, reg_type, Some(bytes))
            .ok()
            .map_err(|e| format!("RegSetValueExW failed: {e}"));
        let _ = RegCloseKey(hkey);
        res
    }
}

fn delete_reg_value(root: HKEY, subkey: &str, value_name: Option<&str>) -> Result<(), String> {
    let sub_w = to_wide(subkey);
    let val_w = value_name.map(to_wide);
    let val_ptr = val_w
        .as_ref()
        .map(|v| PCWSTR(v.as_ptr()))
        .unwrap_or(PCWSTR::null());
    let mut hkey = HKEY::default();
    unsafe {
        let open_err = RegOpenKeyExW(root, PCWSTR(sub_w.as_ptr()), 0, KEY_WRITE, &mut hkey);
        if open_err == ERROR_FILE_NOT_FOUND {
            return Ok(());
        }
        open_err
            .ok()
            .map_err(|e| format!("RegOpenKeyExW failed: {e}"))?;
        let del_err = RegDeleteValueW(hkey, val_ptr);
        let _ = RegCloseKey(hkey);
        if del_err == ERROR_FILE_NOT_FOUND {
            Ok(())
        } else {
            del_err
                .ok()
                .map_err(|e| format!("RegDeleteValueW failed: {e}"))
        }
    }
}

fn read_hkcu_dword(subkey: &str, value_name: &str) -> Option<u32> {
    let sub_w = to_wide(subkey);
    let mut hkey = HKEY::default();
    unsafe {
        if RegOpenKeyExW(
            HKEY_CURRENT_USER,
            PCWSTR(sub_w.as_ptr()),
            0,
            KEY_READ,
            &mut hkey,
        )
        .is_err()
        {
            return None;
        }
        let val = read_dword(hkey, value_name);
        let _ = RegCloseKey(hkey);
        val
    }
}

fn write_hkcu_dword(subkey: &str, value_name: &str, val: u32) -> Result<(), String> {
    let sub_w = to_wide(subkey);
    let val_w = to_wide(value_name);
    let mut hkey = HKEY::default();
    unsafe {
        RegCreateKeyW(HKEY_CURRENT_USER, PCWSTR(sub_w.as_ptr()), &mut hkey)
            .ok()
            .map_err(|e| format!("RegCreateKeyW failed: {e}"))?;
        let bytes = val.to_le_bytes();
        let res = RegSetValueExW(hkey, PCWSTR(val_w.as_ptr()), 0, REG_DWORD, Some(&bytes))
            .ok()
            .map_err(|e| format!("RegSetValueExW failed: {e}"));
        let _ = RegCloseKey(hkey);
        res
    }
}

/// Suppresses or restores Windows system notification sounds while Pixel Pal renders notifications.
/// Backs up original Registry values atomically to `suppressed_notif_sounds.json` BEFORE modifying
/// Registry so original sounds are always restored cleanly on disable, exit, or crash recovery.
fn restore_windows_notification_sounds_locked() {
    let Some(backup_path) = suppressed_notif_sounds_path() else {
        return;
    };
    let _ = restore_notif_sounds_from_file(
        &backup_path,
        |v| write_hkcu_dword(NOTIF_SETTINGS_SUBKEY, NOTIF_SOUND_ALLOW_VAL, v),
        || delete_reg_value(HKEY_CURRENT_USER, NOTIF_SETTINGS_SUBKEY, Some(NOTIF_SOUND_ALLOW_VAL)),
        |ev, entry| {
            let subkey = format!("AppEvents\\Schemes\\Apps\\.Default\\{ev}\\.Current");
            write_reg_string_typed(HKEY_CURRENT_USER, &subkey, None, entry)
        },
        |ev| {
            let subkey = format!("AppEvents\\Schemes\\Apps\\.Default\\{ev}\\.Current");
            delete_reg_value(HKEY_CURRENT_USER, &subkey, None)
        },
    );
}

pub fn set_windows_notification_sounds_suppressed(suppress: bool) {
    let _guard = NOTIF_SOUNDS_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    if !suppress {
        restore_windows_notification_sounds_locked();
        return;
    }
    let Some(backup_path) = suppressed_notif_sounds_path() else {
        return;
    };

    // Record original user values once before overwriting anything.
    if !backup_path.exists() {
        let mut scheme_sounds = HashMap::new();
        for &ev in NOTIF_SOUND_EVENTS {
            let subkey = format!("AppEvents\\Schemes\\Apps\\.Default\\{ev}\\.Current");
            let Ok(orig) = read_reg_string_exact(HKEY_CURRENT_USER, &subkey, None) else {
                return;
            };
            scheme_sounds.insert(ev.to_string(), orig);
        }
        let backup = SuppressedNotifSoundsBackup {
            global_allow_sound: read_hkcu_dword(NOTIF_SETTINGS_SUBKEY, NOTIF_SOUND_ALLOW_VAL),
            scheme_sounds,
        };
        let Ok(json) = serde_json::to_string_pretty(&backup) else {
            return;
        };
        if write_file_atomic(&backup_path, &json).is_err() {
            return;
        }
    }

    let _ = write_hkcu_dword(NOTIF_SETTINGS_SUBKEY, NOTIF_SOUND_ALLOW_VAL, 0);
    let empty_sz = RegStringEntry {
        value: String::new(),
        expand_sz: false,
    };
    for &ev in NOTIF_SOUND_EVENTS {
        let subkey = format!("AppEvents\\Schemes\\Apps\\.Default\\{ev}\\.Current");
        let _ = write_reg_string_typed(HKEY_CURRENT_USER, &subkey, None, &empty_sz);
    }
}

fn restore_notif_sounds_from_file<FGlobalSet, FGlobalDel, FSchemeSet, FSchemeDel>(
    backup_path: &Path,
    mut set_global: FGlobalSet,
    mut del_global: FGlobalDel,
    mut set_scheme: FSchemeSet,
    mut del_scheme: FSchemeDel,
) -> bool
where
    FGlobalSet: FnMut(u32) -> Result<(), String>,
    FGlobalDel: FnMut() -> Result<(), String>,
    FSchemeSet: FnMut(&str, &RegStringEntry) -> Result<(), String>,
    FSchemeDel: FnMut(&str) -> Result<(), String>,
{
    if !backup_path.exists() {
        return true;
    }
    let Ok(raw) = std::fs::read_to_string(backup_path) else {
        return false;
    };
    let Ok(backup) = serde_json::from_str::<SuppressedNotifSoundsBackup>(&raw) else {
        return false;
    };
    let mut all_ok = true;
    match backup.global_allow_sound {
        Some(v) => {
            if set_global(v).is_err() {
                all_ok = false;
            }
        }
        None => {
            if del_global().is_err() {
                all_ok = false;
            }
        }
    }
    for (ev, orig) in &backup.scheme_sounds {
        let res = match orig {
            Some(entry) => set_scheme(ev, entry),
            None => del_scheme(ev),
        };
        if res.is_err() {
            all_ok = false;
        }
    }
    if all_ok {
        let _ = std::fs::remove_file(backup_path);
    }
    all_ok
}

/// Restores any Windows notification sound Registry overrides recorded in `suppressed_notif_sounds.json`.
/// Retains the backup file if reading, parsing, or any Registry restoration fails so a future
/// attempt can still recover the user's original notification sounds.
pub fn restore_windows_notification_sounds_emergency() {
    let _guard = match NOTIF_SOUNDS_LOCK.try_lock() {
        Ok(g) => g,
        Err(TryLockError::Poisoned(p)) => p.into_inner(),
        Err(TryLockError::WouldBlock) => return,
    };
    restore_windows_notification_sounds_locked();
}

/// Emergency cleanup called on exit, WM_ENDSESSION, panic hook, and startup self-heal.
/// Panic-safe and non-deadlocking: runs toast banner and notification sound restoration independently.
pub fn emergency_restore_all_windows_overrides() {
    let _ = std::panic::catch_unwind(restore_windows_toasts_emergency);
    let _ = std::panic::catch_unwind(restore_windows_notification_sounds_emergency);
}

const KEYBOARD_CP_SUBKEY: &str = "Control Panel\\Keyboard";
const PRTSC_SNIPPING_VAL: &str = "PrintScreenKeyForSnippingEnabled";

/// Returns `true` when Windows' built-in Print Screen → Snipping Tool binding is disabled in Registry.
pub fn is_system_prtsc_disabled() -> bool {
    read_hkcu_dword(KEYBOARD_CP_SUBKEY, PRTSC_SNIPPING_VAL) == Some(0)
}

/// Toggles `HKCU\Control Panel\Keyboard\PrintScreenKeyForSnippingEnabled` (`0` = disabled, `1` = enabled)
/// and broadcasts `WM_SETTINGCHANGE("Keyboard")`.
pub fn set_system_prtsc_disabled(disable: bool) -> Result<(), String> {
    write_hkcu_dword(KEYBOARD_CP_SUBKEY, PRTSC_SNIPPING_VAL, if disable { 0 } else { 1 })?;
    unsafe {
        let _ = SendMessageTimeoutW(
            HWND_BROADCAST,
            WM_SETTINGCHANGE,
            WPARAM(0),
            LPARAM(w!("Keyboard").as_ptr() as isize),
            SMTO_ABORTIFHUNG,
            250,
            None,
        );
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
    !(low.contains("notifyicongeneratedaumid")
        || low.starts_with("windows.systemtoast")
        || low.starts_with("windows.actioncenter")
        || low.starts_with("windows.system.") || low.starts_with("microsoft.windows.inputswitch"))
}

const PKEY_APPUSERMODEL_ID: PROPERTYKEY = PROPERTYKEY {
    fmtid: GUID::from_u128(0x9F4C2855_9F79_4B39_A8D0_E1D42DE1D5F3),
    pid: 5,
};
const PKEY_APPUSERMODEL_TOAST_ACTIVATOR_CLSID: PROPERTYKEY = PROPERTYKEY {
    fmtid: GUID::from_u128(0x9F4C2855_9F79_4B39_A8D0_E1D42DE1D5F3),
    pid: 26,
};

const TOAST_ACTIVATOR_NEG_CACHE_TTL: Duration = Duration::from_secs(60);

#[derive(Clone, Copy)]
struct CachedToastActivator {
    clsid: Option<GUID>,
    cached_at: Instant,
}

static TOAST_ACTIVATOR_CACHE: LazyLock<Mutex<HashMap<String, CachedToastActivator>>> =
    LazyLock::new(|| Mutex::new(HashMap::new()));

fn read_reg_string(root: HKEY, subkey: &str, value_name: &str) -> Option<String> {
    let sub_w = to_wide(subkey);
    let val_w = to_wide(value_name);
    let mut hkey = HKEY::default();
    unsafe {
        if RegOpenKeyExW(root, PCWSTR(sub_w.as_ptr()), 0, KEY_READ, &mut hkey).is_err() {
            return None;
        }
        let mut cb: u32 = 0;
        let query_len = RegQueryValueExW(
            hkey,
            PCWSTR(val_w.as_ptr()),
            None,
            None,
            None,
            Some(&mut cb),
        );
        if query_len.is_err() || !(2..=4096).contains(&cb) {
            let _ = RegCloseKey(hkey);
            return None;
        }
        let mut buf = vec![0u16; (cb as usize).div_ceil(2)];
        let ok = RegQueryValueExW(
            hkey,
            PCWSTR(val_w.as_ptr()),
            None,
            None,
            Some(buf.as_mut_ptr() as *mut u8),
            Some(&mut cb),
        )
        .is_ok();
        let _ = RegCloseKey(hkey);
        if !ok {
            return None;
        }
        let len = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
        let s = String::from_utf16_lossy(&buf[..len]).trim().to_string();
        (!s.is_empty()).then_some(s)
    }
}

fn parse_guid_string(raw: &str) -> Option<GUID> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    let braced = if trimmed.starts_with('{') && trimmed.ends_with('}') {
        trimmed.to_string()
    } else {
        format!("{{{trimmed}}}")
    };
    let wide = to_wide(&braced);
    unsafe { CLSIDFromString(PCWSTR(wide.as_ptr())).ok() }
}

fn collect_shortcut_activators(dir: &Path, depth: u8, out: &mut HashMap<String, GUID>) {
    if depth > 4 {
        return;
    }
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            collect_shortcut_activators(&path, depth + 1, out);
            continue;
        }
        if !path
            .extension()
            .and_then(|e| e.to_str())
            .map(|s| s.eq_ignore_ascii_case("lnk"))
            .unwrap_or(false)
        {
            continue;
        }
        let Some(path_str) = path.to_str() else {
            continue;
        };
        let wide = to_wide(path_str);
        unsafe {
            let Ok(item) =
                SHCreateItemFromParsingName::<_, _, IShellItem2>(PCWSTR(wide.as_ptr()), None)
            else {
                continue;
            };
            let Ok(clsid) = item.GetCLSID(&PKEY_APPUSERMODEL_TOAST_ACTIVATOR_CLSID) else {
                continue;
            };
            let Ok(aumid_pwstr) = item.GetString(&PKEY_APPUSERMODEL_ID) else {
                continue;
            };
            let aumid = aumid_pwstr.to_string().unwrap_or_default();
            CoTaskMemFree(Some(aumid_pwstr.0 as *const _));
            let trimmed = aumid.trim();
            if !trimmed.is_empty() {
                out.insert(trimmed.to_lowercase(), clsid);
            }
        }
    }
}

fn resolve_toast_activator_clsid(primary_id: &str) -> Option<GUID> {
    let trimmed = primary_id.trim();
    if trimmed.is_empty() {
        return None;
    }
    let key_lower = trimmed.to_lowercase();
    if let Ok(cache) = TOAST_ACTIVATOR_CACHE.lock() {
        if let Some(&cached) = cache.get(&key_lower) {
            if cached.clsid.is_some() || cached.cached_at.elapsed() < TOAST_ACTIVATOR_NEG_CACHE_TTL
            {
                return cached.clsid;
            }
        }
    }

    // 1. Registry-registered CustomActivator (HKCU then HKLM)
    let reg_subkey = format!("SOFTWARE\\Classes\\AppUserModelId\\{trimmed}");
    for root in [HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE] {
        if let Some(raw) = read_reg_string(root, &reg_subkey, "CustomActivator") {
            if let Some(clsid) = parse_guid_string(&raw) {
                if let Ok(mut cache) = TOAST_ACTIVATOR_CACHE.lock() {
                    cache.insert(
                        key_lower,
                        CachedToastActivator {
                            clsid: Some(clsid),
                            cached_at: Instant::now(),
                        },
                    );
                }
                return Some(clsid);
            }
        }
    }

    // 2. Start Menu & pinned taskbar shortcuts (Chrome, Edge, Telegram, Electron apps, etc.)
    let mut found = HashMap::new();
    if let Some(pd) = std::env::var_os("ProgramData") {
        let p = PathBuf::from(pd)
            .join("Microsoft")
            .join("Windows")
            .join("Start Menu")
            .join("Programs");
        collect_shortcut_activators(&p, 0, &mut found);
    }
    if let Some(ad) = std::env::var_os("APPDATA") {
        let p = PathBuf::from(&ad)
            .join("Microsoft")
            .join("Windows")
            .join("Start Menu")
            .join("Programs");
        collect_shortcut_activators(&p, 0, &mut found);
        let pinned = PathBuf::from(ad)
            .join("Microsoft")
            .join("Internet Explorer")
            .join("Quick Launch")
            .join("User Pinned")
            .join("TaskBar");
        collect_shortcut_activators(&pinned, 0, &mut found);
    }

    let result = found.get(&key_lower).copied();
    let now = Instant::now();
    if let Ok(mut cache) = TOAST_ACTIVATOR_CACHE.lock() {
        for (k, v) in found {
            cache.insert(
                k,
                CachedToastActivator {
                    clsid: Some(v),
                    cached_at: now,
                },
            );
        }
        cache.insert(
            key_lower,
            CachedToastActivator {
                clsid: result,
                cached_at: now,
            },
        );
    }
    result
}

fn try_activate_toast_com(primary_id: &str, launch_args: &str) -> bool {
    let Some(clsid) = resolve_toast_activator_clsid(primary_id) else {
        return false;
    };
    let aumid_w = to_wide(primary_id);
    let args_w = to_wide(launch_args);
    unsafe {
        let _ = AllowSetForegroundWindow(ASFW_ANY);
        let Ok(callback) = CoCreateInstance::<_, INotificationActivationCallback>(
            &clsid,
            None,
            CLSCTX_LOCAL_SERVER | CLSCTX_INPROC_SERVER,
        ) else {
            return false;
        };
        callback
            .Activate(PCWSTR(aumid_w.as_ptr()), PCWSTR(args_w.as_ptr()), &[])
            .is_ok()
    }
}

fn try_activate_uwp_with_args(primary_id: &str, launch_args: &str) -> bool {
    if !primary_id.contains('!') {
        return false;
    }
    let aumid_w = to_wide(primary_id);
    let args_w = to_wide(launch_args);
    unsafe {
        let _ = AllowSetForegroundWindow(ASFW_ANY);
        let Ok(mgr) = CoCreateInstance::<_, IApplicationActivationManager>(
            &ApplicationActivationManager,
            None,
            CLSCTX_LOCAL_SERVER | CLSCTX_INPROC_SERVER,
        ) else {
            return false;
        };
        mgr.ActivateApplication(PCWSTR(aumid_w.as_ptr()), PCWSTR(args_w.as_ptr()), AO_NONE)
            .is_ok()
    }
}

fn extract_launch_url(launch_args: &str) -> Option<String> {
    let trimmed = launch_args.trim();
    if trimmed.is_empty() {
        return None;
    }
    // Direct URL
    if trimmed.starts_with("https://") || trimmed.starts_with("http://") {
        return Some(trimmed.to_string());
    }
    // Pipe-delimited payload (Chrome/Edge/Chromium: 0|0|Default|Chrome|0|https://example.com/|p#...)
    for part in trimmed.split('|') {
        let p = part.trim();
        if p.starts_with("https://") || p.starts_with("http://") {
            return Some(p.to_string());
        }
    }
    // Generic fallback: whitespace/quote delimited URL token
    for tok in trimmed.split_whitespace() {
        let t = tok.trim_matches(|c| matches!(c, '"' | '\'' | '<' | '>' | '(' | ')' | ','));
        if t.starts_with("https://") || t.starts_with("http://") {
            return Some(t.to_string());
        }
    }
    None
}

fn shell_open_target(target: &str) -> bool {
    let verb = to_wide("open");
    let target_w = to_wide(target);
    let res = unsafe {
        let _ = AllowSetForegroundWindow(ASFW_ANY);
        ShellExecuteW(
            HWND::default(),
            PCWSTR(verb.as_ptr()),
            PCWSTR(target_w.as_ptr()),
            PCWSTR::null(),
            PCWSTR::null(),
            SW_SHOW,
        )
    };
    (res.0 as isize) > 32
}

/// Activate a Windows toast notification like clicking it in the native Action Center.
/// Runs all COM and `ShellExecuteW` activation on a short background worker so the UI thread
/// never blocks or pumps nested STA messages while `APP` is borrowed.
pub fn activate_notification(
    primary_id: &str,
    app_name: &str,
    launch_args: &str,
    activation_type: &str,
) -> Result<bool, String> {
    unsafe {
        let _ = AllowSetForegroundWindow(ASFW_ANY);
    }

    let primary_owned = primary_id.trim().to_string();
    let app_owned = app_name.to_string();
    let launch_owned = launch_args.to_string();
    let is_protocol = activation_type.eq_ignore_ascii_case("protocol");

    std::thread::spawn(move || {
        let com_ok = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED).is_ok() };

        let mut activated = false;

        // Protocol activation (e.g. nvidiaapp://..., custom URI schemes)
        if is_protocol && !launch_owned.trim().is_empty() {
            activated = shell_open_target(launch_owned.trim());
        }

        if !activated && !launch_owned.is_empty() && !primary_owned.is_empty() {
            activated = try_activate_toast_com(&primary_owned, &launch_owned)
                || try_activate_uwp_with_args(&primary_owned, &launch_owned)
                || extract_launch_url(&launch_owned)
                    .map(|url| shell_open_target(&url))
                    .unwrap_or(false);
        }

        if !activated {
            let _ = activate_notification_app(&primary_owned, &app_owned);
        }

        if com_ok {
            unsafe {
                CoUninitialize();
            }
        }
    });

    Ok(true)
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

    Ok(can_activate_via_apps_folder(primary_id) && shell_open_target(&format!("shell:AppsFolder\\{}", primary_id.trim())))
}

fn windows_current_build() -> u32 {
    let subkey = to_wide("SOFTWARE\\Microsoft\\Windows NT\\CurrentVersion");
    let value_name = to_wide("CurrentBuildNumber");
    let mut hkey = HKEY::default();
    let ok = unsafe {
        RegOpenKeyExW(HKEY_LOCAL_MACHINE, PCWSTR(subkey.as_ptr()), 0, KEY_READ, &mut hkey).is_ok()
    };
    if !ok {
        return 0;
    }
    let mut buf = [0u16; 32];
    let mut cb = (buf.len() * 2) as u32;
    let res = unsafe {
        RegQueryValueExW(
            hkey,
            PCWSTR(value_name.as_ptr()),
            None,
            None,
            Some(buf.as_mut_ptr() as *mut u8),
            Some(&mut cb),
        )
    };
    unsafe {
        let _ = RegCloseKey(hkey);
    }
    if res.is_err() {
        return 0;
    }
    let len = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
    String::from_utf16_lossy(&buf[..len]).trim().parse().unwrap_or(0)
}

/// Detects the right Windows Settings `ms-settings:` URI hosting the Print Screen capture toggle.
/// On Windows 11 24H2+ / 26H2, Microsoft moved the Print Screen toggle from
/// `ms-settings:easeofaccess-keyboard` to `ms-settings:devices-keyboard` (Bluetooth & devices -> Keyboard).
pub fn windows_keyboard_settings_uri() -> &'static str {
    static CACHED_URI: OnceLock<&'static str> = OnceLock::new();
    CACHED_URI.get_or_init(|| {
        if let Some(windir) = std::env::var_os("WINDIR") {
            let dir = PathBuf::from(windir).join("ImmersiveControlPanel").join("Settings");
            if let Ok(entries) = std::fs::read_dir(dir) {
                for entry in entries.flatten() {
                    let path = entry.path();
                    if path
                        .extension()
                        .and_then(|e| e.to_str())
                        .map(|s| s.eq_ignore_ascii_case("xml"))
                        .unwrap_or(false)
                    {
                        if let Ok(raw) = std::fs::read_to_string(&path) {
                            if let Some(pos) = raw.find("UsePrintScreenKeyForSnipping") {
                                let mut start = pos.saturating_sub(400);
                                while start > 0 && !raw.is_char_boundary(start) {
                                    start -= 1;
                                }
                                let ctx = &raw[start..pos];
                                if ctx.contains("SettingsPageDevicesKeyboard") {
                                    return "ms-settings:devices-keyboard";
                                }
                                if ctx.contains("SettingsPageEaseOfAccessKeyboard") {
                                    return "ms-settings:easeofaccess-keyboard";
                                }
                            }
                        }
                    }
                }
            }
        }
        if windows_current_build() >= 26100 {
            "ms-settings:devices-keyboard"
        } else {
            "ms-settings:easeofaccess-keyboard"
        }
    })
}

/// Opens the Windows Settings Keyboard page via `ms-settings:` so the user can toggle
/// "Use the Print screen key to open screen capture" with immediate effect.
pub fn open_windows_keyboard_settings() -> bool {
    unsafe {
        let _ = AllowSetForegroundWindow(ASFW_ANY);
    }
    let uri = windows_keyboard_settings_uri().to_string();
    std::thread::spawn(move || {
        let com_ok = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED).is_ok() };
        let _ = shell_open_target(&uri);
        if com_ok {
            unsafe {
                CoUninitialize();
            }
        }
    });
    true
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

fn is_on_fixed_drive(path: &Path) -> bool {
    const DRIVE_FIXED: u32 = 3;
    #[link(name = "kernel32")]
    extern "system" {
        fn GetVolumePathNameW(
            lpsz_file_name: *const u16,
            lpsz_volume_path_name: *mut u16,
            cch_buffer_length: u32,
        ) -> i32;
    }
    let check_fixed = |candidate: &Path| -> bool {
        let path_str = candidate.to_string_lossy();
        if path_str.is_empty()
            || path_str.starts_with(r"\\?\UNC\")
            || (path_str.starts_with(r"\\") && !path_str.starts_with(r"\\?\"))
        {
            return false;
        }
        let clean = path_str.strip_prefix(r"\\?\").unwrap_or(&path_str);
        let wide_path = to_wide(clean);
        let mut vol_buf = [0u16; 260];
        let ok = unsafe {
            GetVolumePathNameW(
                wide_path.as_ptr(),
                vol_buf.as_mut_ptr(),
                vol_buf.len() as u32,
            )
        };
        if ok == 0 {
            return false;
        }
        let drive_type =
            unsafe { windows::Win32::Storage::FileSystem::GetDriveTypeW(PCWSTR(vol_buf.as_ptr())) };
        drive_type == DRIVE_FIXED
    };

    // First verify the non-canonicalized path itself (or its non-canonicalized parent directory)
    // sits on a fixed volume so a symlink on a removable/network drive pointing to C:\ is rejected.
    let raw_ok = check_fixed(path)
        || path
            .parent()
            .filter(|p| !p.as_os_str().is_empty())
            .is_some_and(check_fixed);
    if !raw_ok {
        return false;
    }

    // Also verify the canonicalized target if it resolves (so a symlink on C:\ pointing to a
    // removable or network drive is rejected too).
    if let Ok(target) = std::fs::canonicalize(path) {
        if !check_fixed(&target) {
            return false;
        }
    }
    true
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
        if !is_on_fixed_drive(p) {
            return Err(
                "Refusing silent delete on non-fixed volume without guaranteed Recycle Bin".into(),
            );
        }
        wide_list.extend(p.as_os_str().encode_wide());
        wide_list.push(0);
        count += 1;
    }
    if count == 0 {
        return Ok(0);
    }
    wide_list.push(0);

    // Run SHFileOperationW on a dedicated STA worker (1 MB stack for Shell extensions) so it never
    // pumps the main UI message loop (avoiding APP RefCell re-entrancy).
    let (tx, rx) = std::sync::mpsc::channel();
    let spawn_res = std::thread::Builder::new()
        .name("recycle-bin".into())
        .stack_size(1024 * 1024)
        .spawn(move || {
            let com_ok = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED).is_ok() };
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
            if com_ok {
                unsafe {
                    CoUninitialize();
                }
            }
            let out = if res != 0 {
                Err(format!("SHFileOperationW failed with code {res}"))
            } else if op.fAnyOperationsAborted.as_bool() {
                Err("Recycle Bin operation was aborted".into())
            } else {
                Ok(count)
            };
            let _ = tx.send(out);
        });

    if let Err(e) = spawn_res {
        return Err(format!("Failed to spawn recycle worker: {e}"));
    }

    match rx.recv_timeout(Duration::from_millis(5_000)) {
        Ok(result) => result,
        Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {
            Err("Recycle Bin operation timed out".into())
        }
        Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => {
            Err("Recycle worker terminated unexpectedly".into())
        }
    }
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

/// Borderless games and fullscreen videos do not always set the D3D notification state.
pub fn foreground_covers_monitor() -> bool {
    use windows::Win32::UI::WindowsAndMessaging::{
        GetClassNameW, GetForegroundWindow, GetWindowRect, IsZoomed,
    };
    unsafe {
        let hwnd = GetForegroundWindow();
        let mut r = windows::Win32::Foundation::RECT::default();
        if hwnd.0.is_null() || GetWindowRect(hwnd, &mut r).is_err() {
            return false;
        }
        let m = get_monitor_work_area_for_hwnd(hwnd).monitor;
        if r.left > m.x || r.top > m.y || r.right < m.x + m.w || r.bottom < m.y + m.h {
            return false;
        }
        if IsZoomed(hwnd).as_bool() && (r.left < m.x || r.top < m.y) {
            return false;
        }
        let mut name = [0u16; 64];
        let len = GetClassNameW(hwnd, &mut name);
        !matches!(
            String::from_utf16_lossy(&name[..len as usize]).as_str(),
            "Progman" | "WorkerW" | "Shell_TrayWnd"
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn windows_keyboard_settings_uri_matches_host_os() {
        let uri = windows_keyboard_settings_uri();
        assert!(
            uri == "ms-settings:devices-keyboard" || uri == "ms-settings:easeofaccess-keyboard",
            "unexpected URI: {uri}"
        );
        if windows_current_build() >= 26100 {
            assert_eq!(uri, "ms-settings:devices-keyboard");
        }
    }

    #[test]
    fn extract_launch_url_handles_chromium_and_plain_urls() {
        let chrome_launch = "0|0|Default|Chrome|0|https://www.avito.ru/|p#https://www.avito.ru/#015287";
        assert_eq!(
            extract_launch_url(chrome_launch).as_deref(),
            Some("https://www.avito.ru/")
        );
        assert_eq!(
            extract_launch_url("https://www.youtube.com/watch?v=123").as_deref(),
            Some("https://www.youtube.com/watch?v=123")
        );
        assert_eq!(extract_launch_url("type=click&tag=12345"), None);
    }

    #[test]
    fn trim_process_memory_and_prtsc_query_do_not_panic() {
        trim_process_memory();
        let _ = is_system_prtsc_disabled();
    }

    #[test]
    fn suppressed_notif_sounds_backup_roundtrips_with_expand_sz_and_legacy_format() {
        let mut scheme_sounds = HashMap::new();
        scheme_sounds.insert(
            "Notification.Default".to_string(),
            Some(RegStringEntry {
                value: r"%SystemRoot%\media\Windows Notify System Generic.wav".to_string(),
                expand_sz: true,
            }),
        );
        scheme_sounds.insert(
            "Notification.Mail".to_string(),
            Some(RegStringEntry {
                value: r"C:\Windows\Media\Windows Notify Email.wav".to_string(),
                expand_sz: false,
            }),
        );
        scheme_sounds.insert("Notification.IM".to_string(), None);
        let backup = SuppressedNotifSoundsBackup {
            global_allow_sound: Some(1),
            scheme_sounds,
        };
        let json = serde_json::to_string(&backup).unwrap();
        let parsed: SuppressedNotifSoundsBackup = serde_json::from_str(&json).unwrap();
        assert_eq!(parsed, backup);
        assert!(parsed.scheme_sounds["Notification.Default"].as_ref().unwrap().expand_sz);
        assert!(!parsed.scheme_sounds["Notification.Mail"].as_ref().unwrap().expand_sz);

        // Legacy string-only backup on disk must still deserialize cleanly, inferring expand_sz from `%`
        let legacy_json = r#"{
            "globalAllowSound": 1,
            "schemeSounds": {
                "Notification.Default": "%SystemRoot%\\media\\Windows Notify.wav",
                "Notification.Mail": "C:\\Windows\\Media\\notify.wav",
                "Notification.IM": null
            }
        }"#;
        let legacy: SuppressedNotifSoundsBackup = serde_json::from_str(legacy_json).unwrap();
        assert_eq!(
            legacy.scheme_sounds["Notification.Default"],
            Some(RegStringEntry {
                value: r"%SystemRoot%\media\Windows Notify.wav".to_string(),
                expand_sz: true,
            })
        );
        assert_eq!(
            legacy.scheme_sounds["Notification.Mail"],
            Some(RegStringEntry {
                value: r"C:\Windows\Media\notify.wav".to_string(),
                expand_sz: false,
            })
        );
        assert_eq!(legacy.scheme_sounds["Notification.IM"], None);
    }

    #[test]
    fn notif_sounds_restore_retains_backup_on_failure_and_deletes_on_success() {
        let dir = crate::storage::data_dir().unwrap();
        let backup_path = dir.join("test_restore_backup_preserve.json");
        let mut scheme_sounds = HashMap::new();
        scheme_sounds.insert(
            "Notification.Default".to_string(),
            Some(RegStringEntry {
                value: r"%SystemRoot%\media\notify.wav".to_string(),
                expand_sz: true,
            }),
        );
        let backup = SuppressedNotifSoundsBackup {
            global_allow_sound: Some(1),
            scheme_sounds,
        };
        write_file_atomic(&backup_path, &serde_json::to_string(&backup).unwrap()).unwrap();
        assert!(backup_path.exists());

        // Simulated Registry write failure must preserve the backup file!
        let ok_fail = restore_notif_sounds_from_file(
            &backup_path,
            |_| Ok(()),
            || Ok(()),
            |_, _| Err("simulated registry access denied".to_string()),
            |_| Ok(()),
        );
        assert!(!ok_fail);
        assert!(
            backup_path.exists(),
            "backup file must be retained when any restore write fails"
        );

        // Full success removes the backup file and passes expand_sz=true cleanly
        let mut saw_expand_sz = false;
        let ok_pass = restore_notif_sounds_from_file(
            &backup_path,
            |v| {
                assert_eq!(v, 1);
                Ok(())
            },
            || Ok(()),
            |ev, entry| {
                if ev == "Notification.Default" {
                    saw_expand_sz = entry.expand_sz;
                }
                Ok(())
            },
            |_| Ok(()),
        );
        assert!(ok_pass);
        assert!(saw_expand_sz);
        assert!(
            !backup_path.exists(),
            "backup file should be deleted after complete restore"
        );
    }

    #[test]
    fn non_fixed_unc_path_rejected_for_silent_recycle() {
        assert!(!is_on_fixed_drive(Path::new(r"\\server\share\test.txt")));
        assert!(!is_on_fixed_drive(Path::new(r"\\?\UNC\server\share\test.txt")));
        assert!(!is_on_fixed_drive(Path::new("")));
        assert!(is_on_fixed_drive(&std::env::temp_dir()));
    }
}
