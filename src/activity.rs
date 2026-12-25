use serde::Serialize;
use std::collections::HashSet;
#[cfg(windows)]
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, AtomicU8, Ordering};
use std::time::{Duration, Instant};
#[cfg(windows)]
use std::time::SystemTime;
#[cfg(windows)]
use windows::core::{PCWSTR, PWSTR};
#[cfg(windows)]
use windows::Media::Control::{
    GlobalSystemMediaTransportControlsSessionManager,
    GlobalSystemMediaTransportControlsSessionPlaybackStatus,
};
#[cfg(windows)]
use windows::Win32::Foundation::{CloseHandle, ERROR_NO_MORE_ITEMS};
#[cfg(windows)]
use windows::Win32::Storage::FileSystem::{GetDriveTypeW, GetLogicalDrives};
#[cfg(windows)]
use windows::Win32::System::Registry::{
    RegCloseKey, RegEnumKeyExW, RegOpenKeyExW, RegQueryValueExW, HKEY, HKEY_CURRENT_USER,
    KEY_ENUMERATE_SUB_KEYS, KEY_READ, REG_QWORD,
};
#[cfg(windows)]
use windows::Win32::System::Threading::{
    OpenProcess, QueryFullProcessImageNameW, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION,
};
#[cfg(windows)]
use windows::Win32::UI::Input::KeyboardAndMouse::GetAsyncKeyState;
#[cfg(windows)]
use windows::Win32::UI::Shell::{SHQueryRecycleBinW, SHQUERYRBINFO};
#[cfg(windows)]
use windows::Win32::UI::WindowsAndMessaging::{
    GetForegroundWindow, GetWindowTextW, GetWindowThreadProcessId,
};

#[derive(Clone, Default, Debug, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct ActivityPayload {
    pub activity: String,
    pub is_typing: bool,
    #[serde(skip)]
    pub typing_cpm: u32,
    pub is_music: bool,
    pub is_watching: bool,
    pub is_cleaning: bool,
    pub is_in_call: bool,
    pub app_name: String,
    pub window_title: String,
    #[serde(skip)]
    pub media_source: String,
    #[serde(skip)]
    pub media_position: i64,
    pub media_title: String,
    pub media_artist: String,
    pub media_playing: bool,
    pub has_media_session: bool,
}

/// A finished continuous typing burst (only key-press counts, never which keys).
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TypingSession {
    pub keys: u32,
    pub duration_ms: u64,
}

/// Pause that ends a typing burst for speed measurement.
const TYPING_SESSION_GAP: Duration = Duration::from_millis(2500);
/// Bursts shorter than this are ignored for speed stats.
const TYPING_SESSION_MIN: Duration = Duration::from_secs(10);

mod typing;
pub use typing::shortcut_input;

#[derive(Clone, Debug, Default)]
struct MediaInfo {
    position: i64,
    has_session: bool,
    playing: bool,
    source_app: String,
    title: String,
    artist: String,
}

/// Virtual-key codes that correspond to typing (letters, digits, space, enter, backspace, punctuation).
/// We never record which key was pressed — only whether typing activity occurred.
const TYPING_VKS: &[i32] = &[
    0x08, // Backspace
    0x09, // Tab
    0x0D, // Enter
    0x20, // Space
    0x2E, // Delete
    // 0-9
    0x30, 0x31, 0x32, 0x33, 0x34, 0x35, 0x36, 0x37, 0x38, 0x39,
    // A-Z
    0x41, 0x42, 0x43, 0x44, 0x45, 0x46, 0x47, 0x48, 0x49, 0x4A, 0x4B, 0x4C, 0x4D,
    0x4E, 0x4F, 0x50, 0x51, 0x52, 0x53, 0x54, 0x55, 0x56, 0x57, 0x58, 0x59, 0x5A,
    // OEM punctuation
    0xBA, 0xBB, 0xBC, 0xBD, 0xBE, 0xBF, 0xC0, 0xDB, 0xDC, 0xDD, 0xDE,
];

/// Left and right mouse buttons, tracked separately from keyboard/other input so
/// clicking on the companion (e.g. opening Pixel Hub or poking) does not reset the rest timer.
const PRIMARY_MOUSE_VKS: &[i32] = &[0x01, 0x02];

/// Additional non-typing keys and extra mouse buttons checked purely to distinguish
/// deliberate clicks/keypresses from accidental micro-mouse bumps while resting.
/// We never record which key or button was pressed — only bump a monotonic sequence counter.
const EXPLICIT_NON_TYPING_VKS: &[i32] = &[
    // Extra mouse buttons: MMB, X1, X2
    0x04, 0x05, 0x06,
    // Modifiers, Esc, Navigation, PrintScreen, Insert, Win
    0x10, 0x11, 0x12, 0x1B,
    0x21, 0x22, 0x23, 0x24, 0x25, 0x26, 0x27, 0x28,
    0x2C, 0x2D, 0x5B, 0x5C,
    // Numpad & Function keys F1-F12
    0x60, 0x61, 0x62, 0x63, 0x64, 0x65, 0x66, 0x67, 0x68, 0x69,
    0x6A, 0x6B, 0x6D, 0x6E, 0x6F,
    0x70, 0x71, 0x72, 0x73, 0x74, 0x75, 0x76, 0x77, 0x78, 0x79, 0x7A, 0x7B,
];

static EXPLICIT_INPUT_SEQ: AtomicU64 = AtomicU64::new(0);
static PRIMARY_MOUSE_SEQ: AtomicU64 = AtomicU64::new(0);

/// Monotonic sequence counter incremented whenever any keyboard key or extra mouse button
/// is pressed (never identifies which key). Used by `IdleFilter` to distinguish real
/// input from accidental desk bumps on the mouse sensor.
pub fn explicit_input_seq() -> u64 {
    EXPLICIT_INPUT_SEQ.load(Ordering::Relaxed)
}

/// Monotonic sequence counter incremented whenever the left or right mouse button is pressed.
/// Checked separately from `explicit_input_seq()` so clicks on the companion itself can be ignored.
pub fn primary_mouse_seq() -> u64 {
    PRIMARY_MOUSE_SEQ.load(Ordering::Relaxed)
}

#[cfg(windows)]
struct SmtcSessionEntry {
    source_app: String,
    playing: bool,
    end_time: i64,
    props_at: Instant,
    title: String,
    artist: String,
}

#[cfg(windows)]
#[derive(Default)]
struct SmtcCache {
    /// Caches up to 8 SMTC `(source_app, playing)` sessions independently so e.g. a paused browser
    /// tab and a playing tab from the same browser never overwrite each other.
    entries: Vec<SmtcSessionEntry>,
}

#[cfg(windows)]
impl SmtcCache {
    const MAX_ENTRIES: usize = 8;
    const REFRESH_TTL: Duration = Duration::from_secs(4);

    fn get_cached(
        &self,
        source_app: &str,
        playing: bool,
        end_time: i64,
        force_props_refresh: bool,
        now: Instant,
    ) -> Option<(&str, &str)> {
        if force_props_refresh || source_app.is_empty() {
            return None;
        }
        let entry = self
            .entries
            .iter()
            .find(|e| e.source_app.eq_ignore_ascii_case(source_app) && e.playing == playing)?;
        let timeline_changed = end_time > 0 && end_time != entry.end_time;
        let stale = now.duration_since(entry.props_at) >= Self::REFRESH_TTL;
        if timeline_changed || stale {
            return None;
        }
        Some((entry.title.as_str(), entry.artist.as_str()))
    }

    fn upsert(
        &mut self,
        source_app: String,
        playing: bool,
        end_time: i64,
        now: Instant,
        title: String,
        artist: String,
    ) {
        if let Some(entry) = self
            .entries
            .iter_mut()
            .find(|e| e.source_app.eq_ignore_ascii_case(&source_app) && e.playing == playing)
        {
            entry.end_time = end_time;
            entry.props_at = now;
            entry.title = title;
            entry.artist = artist;
            return;
        }
        if self.entries.len() >= Self::MAX_ENTRIES {
            if let Some((oldest_idx, _)) = self
                .entries
                .iter()
                .enumerate()
                .min_by_key(|(_, e)| e.props_at)
            {
                self.entries.remove(oldest_idx);
            }
        }
        self.entries.push(SmtcSessionEntry {
            source_app,
            playing,
            end_time,
            props_at: now,
            title,
            artist,
        });
    }
}

#[cfg(windows)]
fn current_user_sid_string() -> Option<String> {
    use std::ffi::c_void;
    const TOKEN_QUERY: u32 = 0x0008;
    const TOKEN_USER_CLASS: u32 = 1;

    #[repr(C)]
    struct SidAndAttributes {
        sid: *mut c_void,
        attributes: u32,
    }
    #[repr(C)]
    struct TokenUser {
        user: SidAndAttributes,
    }

    #[link(name = "kernel32")]
    extern "system" {
        fn GetCurrentProcess() -> *mut c_void;
        fn CloseHandle(hobject: *mut c_void) -> i32;
        fn LocalFree(hmem: *mut c_void) -> *mut c_void;
    }
    #[link(name = "advapi32")]
    extern "system" {
        fn OpenProcessToken(
            process_handle: *mut c_void,
            desired_access: u32,
            token_handle: *mut *mut c_void,
        ) -> i32;
        fn GetTokenInformation(
            token_handle: *mut c_void,
            token_information_class: u32,
            token_information: *mut c_void,
            token_information_length: u32,
            return_length: *mut u32,
        ) -> i32;
        fn ConvertSidToStringSidW(sid: *mut c_void, string_sid: *mut *mut u16) -> i32;
    }

    unsafe {
        let mut token: *mut c_void = std::ptr::null_mut();
        if OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token) == 0 || token.is_null() {
            return None;
        }
        let mut needed: u32 = 0;
        let _ = GetTokenInformation(
            token,
            TOKEN_USER_CLASS,
            std::ptr::null_mut(),
            0,
            &mut needed,
        );
        if needed == 0 || needed > 65_536 {
            let _ = CloseHandle(token);
            return None;
        }
        let words = (needed as usize).div_ceil(std::mem::size_of::<usize>());
        let mut buf = vec![0usize; words];
        let buf_bytes = (words * std::mem::size_of::<usize>()) as u32;
        let mut returned: u32 = 0;
        let ok = GetTokenInformation(
            token,
            TOKEN_USER_CLASS,
            buf.as_mut_ptr() as *mut c_void,
            buf_bytes,
            &mut returned,
        );
        let _ = CloseHandle(token);
        if ok == 0 || (returned as usize) < std::mem::size_of::<TokenUser>() {
            return None;
        }
        let token_user: TokenUser = std::ptr::read_unaligned(buf.as_ptr() as *const TokenUser);
        if token_user.user.sid.is_null() {
            return None;
        }
        let mut sid_ptr: *mut u16 = std::ptr::null_mut();
        if ConvertSidToStringSidW(token_user.user.sid, &mut sid_ptr) == 0 || sid_ptr.is_null() {
            return None;
        }
        let mut len = 0usize;
        while *sid_ptr.add(len) != 0 && len < 256 {
            len += 1;
        }
        let sid = String::from_utf16_lossy(std::slice::from_raw_parts(sid_ptr, len));
        let _ = LocalFree(sid_ptr as *mut c_void);
        (!sid.is_empty()).then_some(sid)
    }
}

#[cfg(windows)]
#[derive(Default)]
struct RecycleBinMonitor {
    initialized: bool,
    user_sid: Option<String>,
    sid_dirs: Vec<(PathBuf, Option<SystemTime>, i64)>,
    last_fallback_poll: Option<Instant>,
    last_fallback_count: Option<i64>,
}

#[cfg(windows)]
fn count_recycle_bin_i_files(dir: &Path) -> Option<i64> {
    let entries = std::fs::read_dir(dir).ok()?;
    let mut count = 0i64;
    for entry in entries.flatten() {
        let name = entry.file_name();
        let lossy = name.to_string_lossy();
        if lossy.len() >= 2
            && lossy.as_bytes()[0] == b'$'
            && (lossy.as_bytes()[1] == b'I' || lossy.as_bytes()[1] == b'i')
        {
            count += 1;
        }
    }
    Some(count)
}

#[cfg(windows)]
impl RecycleBinMonitor {
    fn discover_sid_dirs(&mut self) {
        self.sid_dirs.clear();
        if self.user_sid.is_none() {
            self.user_sid = current_user_sid_string();
        }
        let Some(ref sid) = self.user_sid else {
            self.initialized = false;
            return;
        };

        const DRIVE_FIXED: u32 = 3;
        let mask = unsafe { GetLogicalDrives() };
        let mut roots = Vec::new();
        for bit in 0..26u32 {
            if (mask & (1u32 << bit)) == 0 {
                continue;
            }
            let letter = (b'A' + bit as u8) as char;
            let root_w: Vec<u16> = format!("{letter}:\\\0").encode_utf16().collect();
            if unsafe { GetDriveTypeW(PCWSTR(root_w.as_ptr())) } == DRIVE_FIXED {
                roots.push(PathBuf::from(format!("{letter}:\\$Recycle.Bin")));
            }
        }
        if roots.is_empty() {
            if let Ok(sys_drive) = std::env::var("SystemDrive") {
                roots.push(PathBuf::from(format!("{sys_drive}\\$Recycle.Bin")));
            }
        }
        for rb_root in roots {
            let user_dir = rb_root.join(sid);
            if !user_dir.is_dir() {
                continue;
            }
            if let Some(cnt) = count_recycle_bin_i_files(&user_dir) {
                let mtime = std::fs::metadata(&user_dir)
                    .and_then(|m| m.modified())
                    .ok();
                self.sid_dirs.push((user_dir, mtime, cnt));
            }
        }
        // Only latch initialized once at least one current-user $Recycle.Bin\<SID> dir exists.
        self.initialized = !self.sid_dirs.is_empty();
    }

    fn poll(&mut self, now: Instant) -> Option<i64> {
        if !self.initialized {
            let should_probe = self
                .last_fallback_poll
                .is_none_or(|t| now.duration_since(t) >= Duration::from_secs(10));
            if should_probe {
                self.discover_sid_dirs();
                if !self.sid_dirs.is_empty() {
                    return Some(self.sid_dirs.iter().map(|(_, _, c)| *c).sum());
                }
            }
        }
        if !self.sid_dirs.is_empty() {
            let mut total = 0i64;
            for (dir, cached_mtime, cached_cnt) in &mut self.sid_dirs {
                let mtime = std::fs::metadata(dir.as_path())
                    .and_then(|m| m.modified())
                    .ok();
                if mtime != *cached_mtime || mtime.is_none() {
                    if let Some(cnt) = count_recycle_bin_i_files(dir.as_path()) {
                        *cached_cnt = cnt;
                        *cached_mtime = mtime;
                    }
                }
                total += *cached_cnt;
            }
            return Some(total);
        }
        // Fallback only if no readable current-user $Recycle.Bin\<SID> dir exists yet (throttled to 10s)
        if self
            .last_fallback_poll
            .is_some_and(|t| now.duration_since(t) < Duration::from_secs(10))
        {
            return self.last_fallback_count;
        }
        self.last_fallback_poll = Some(now);
        self.last_fallback_count = query_recycle_bin_count();
        self.last_fallback_count
    }
}

pub struct ActivityTracker {
    #[cfg(windows)]
    prev_keys: [bool; TYPING_VKS.len()],
    #[cfg(windows)]
    media_mgr: Option<GlobalSystemMediaTransportControlsSessionManager>,
    #[cfg(windows)]
    smtc_cache: SmtcCache,
    #[cfg(windows)]
    recycle_mon: RecycleBinMonitor,
    seen_playing_sessions: HashSet<String>,
    typing: typing::Meter,
    last_recycle_items: Option<i64>,
    cleaning_until: Option<Instant>,
    cached_media: MediaInfo,
    last_media_poll: Instant,
    last_recycle_poll: Instant,
    cached_mic_in_call: bool,
    last_mic_poll: Instant,
}

impl ActivityTracker {
    pub fn new() -> Self {
        #[cfg(windows)]
        let mut prev_keys = [false; TYPING_VKS.len()];
        // Prime GetAsyncKeyState low-order "pressed since last call" bits once on startup.
        #[cfg(windows)]
        if !cfg!(test) {
            unsafe {
                for (down, &vk) in prev_keys.iter_mut().zip(TYPING_VKS) {
                    *down = GetAsyncKeyState(vk) < 0;
                }
                for &vk in EXPLICIT_NON_TYPING_VKS.iter().chain(PRIMARY_MOUSE_VKS) {
                    let _ = GetAsyncKeyState(vk);
                }
            }
        }
        #[cfg(not(windows))]
        let initial_items = query_recycle_bin_count();
        #[cfg(windows)]
        let initial_items = None;
        let past = Instant::now()
            .checked_sub(Duration::from_secs(10))
            .unwrap_or_else(Instant::now);
        Self {
            #[cfg(windows)]
            prev_keys,
            #[cfg(windows)]
            media_mgr: None,
            #[cfg(windows)]
            smtc_cache: SmtcCache::default(),
            #[cfg(windows)]
            recycle_mon: RecycleBinMonitor::default(),
            seen_playing_sessions: HashSet::new(),
            typing: typing::Meter::default(),
            last_recycle_items: initial_items,
            cleaning_until: None,
            cached_media: MediaInfo::default(),
            last_media_poll: past,
            last_recycle_poll: past,
            cached_mic_in_call: false,
            last_mic_poll: past,
        }
    }

    /// Call every ~50ms to detect key press edges cleanly without hooks or keylogging.
    pub fn poll_keyboard(&mut self) {
        #[cfg(windows)]
        let (presses, modified, any_explicit, any_primary_mouse) = {
            let mut presses = 0;
            let mut modified = false;
            let mut explicit = false;
            let mut primary = false;
            unsafe {
                for (down, &vk) in self.prev_keys.iter_mut().zip(TYPING_VKS) {
                    let state = GetAsyncKeyState(vk) as u16;
                    explicit |= state & 0x8001 != 0;
                    presses += typing::press_edge(down, state);
                }
                for &vk in EXPLICIT_NON_TYPING_VKS {
                    let active = GetAsyncKeyState(vk) as u16 & 0x8001 != 0;
                    explicit |= active;
                    // Ctrl, Alt, Win. Shift alone is ordinary capitalized text.
                    modified |= active && matches!(vk, 0x11 | 0x12 | 0x5B | 0x5C);
                }
                for &vk in PRIMARY_MOUSE_VKS {
                    primary |= GetAsyncKeyState(vk) as u16 & 0x8001 != 0;
                }
            }
            (presses, modified, explicit, primary)
        };
        #[cfg(target_os = "macos")]
        let (presses, modified, any_explicit, any_primary_mouse) = crate::macos::input_counts();
        if any_explicit {
            EXPLICIT_INPUT_SEQ.fetch_add(1, Ordering::Relaxed);
        }
        if any_primary_mouse {
            PRIMARY_MOUSE_SEQ.fetch_add(1, Ordering::Relaxed);
        }
        self.typing.poll(Instant::now(), presses, modified);
    }

    pub fn take_typing_session(&mut self) -> Option<TypingSession> {
        self.typing.finished.take()
    }

    /// Evaluate current user activity snapshot (call every ~300-500ms).
    pub fn sample(&mut self) -> ActivityPayload {
        let now = Instant::now();

        // 1. Recycle bin check (~every 1.2s, zero Shell COM on Windows via $Recycle.Bin\<SID> mtime)
        if now.duration_since(self.last_recycle_poll) >= Duration::from_millis(1200) {
            self.last_recycle_poll = now;
            #[cfg(windows)]
            let count_opt = self.recycle_mon.poll(now);
            #[cfg(not(windows))]
            let count_opt = query_recycle_bin_count();
            if let Some(count) = count_opt {
                if let Some(prev) = self.last_recycle_items {
                    if count > prev {
                        // User deleted something into Recycle Bin!
                        self.cleaning_until = Some(now + Duration::from_secs(9));
                    } else if count == 0 && prev > 0 {
                        // User emptied the Recycle Bin — also a cleaning moment!
                        self.cleaning_until = Some(now + Duration::from_secs(7));
                    }
                }
                self.last_recycle_items = Some(count);
            }
        }

        // 2. Windows Media (SMTC) check (~every 1.5s, or faster right after a media command)
        let force_media_refresh = take_media_refresh_step();
        if force_media_refresh
            || now.duration_since(self.last_media_poll) >= Duration::from_millis(1500)
        {
            self.last_media_poll = now;
            #[cfg(windows)]
            {
                self.cached_media = query_playing_media_cached(
                    &mut self.media_mgr,
                    &mut self.seen_playing_sessions,
                    &mut self.smtc_cache,
                    force_media_refresh,
                );
            }
            #[cfg(not(windows))]
            {
                self.cached_media = query_playing_media();
            }
        }

        // 3. Active call / microphone check (~every 2.0s)
        if now.duration_since(self.last_mic_poll) >= Duration::from_millis(2000) {
            self.last_mic_poll = now;
            self.cached_mic_in_call = is_call_mic_active();
        }

        let typing_cpm = self.typing.live_cpm(now);
        let is_typing = typing_cpm != 0;

        let is_cleaning = self
            .cleaning_until
            .map(|until| now < until)
            .unwrap_or(false);

        let (app_name, window_title) = get_foreground_app();
        let app_lower = app_name.to_lowercase();
        let title_lower = window_title.to_lowercase();

        // Classify media (background or foreground)
        let media_app = self.cached_media.source_app.to_lowercase();
        let media_title = self.cached_media.title.to_lowercase();

        let fg_is_browser = is_browser_app(&app_lower);
        let fg_is_music = is_music_app(&app_lower) || (fg_is_browser && is_music_title(&title_lower));
        let fg_is_video = is_video_app(&app_lower) || (fg_is_browser && is_video_title(&title_lower));
        let fg_is_vibecoding = is_vibecoding_app(&app_lower, &title_lower);
        let fg_is_coding = is_coding_app(&app_lower);
        let fg_is_gaming = is_gaming_app(&app_lower, &title_lower);
        let fg_is_chatting = is_chat_app(&app_lower);
        let fg_is_reading = is_reading_app(&app_lower, &title_lower, fg_is_browser);

        let media_is_video = self.cached_media.playing
            && (is_video_app(&media_app)
                || (is_video_title(&media_title) && !is_music_title(&media_title))
                || (is_browser_app(&media_app) && fg_is_video));

        let media_is_music = self.cached_media.playing
            && (is_music_app(&media_app)
                || is_music_title(&media_title)
                || (!media_is_video && !fg_is_video));

        let is_music = media_is_music || fg_is_music;
        let is_watching = fg_is_video || media_is_video;
        let is_in_call = self.cached_mic_in_call || is_call_window(&app_lower, &title_lower);

        // Pick primary activity by priority
        let activity = if is_cleaning {
            "cleaning"
        } else if is_watching && !is_typing {
            "watching"
        } else if fg_is_gaming {
            "gaming"
        } else if fg_is_vibecoding {
            "vibecoding"
        } else if fg_is_coding {
            "coding"
        } else if is_typing {
            "typing"
        } else if fg_is_chatting {
            "chatting"
        } else if is_watching {
            "watching"
        } else if is_music {
            "music"
        } else if fg_is_reading {
            "reading"
        } else {
            "idle"
        };

        ActivityPayload {
            activity: activity.to_string(),
            is_typing,
            typing_cpm,
            is_music,
            is_watching,
            is_cleaning,
            is_in_call,
            app_name,
            window_title,
            media_source: self.cached_media.source_app.clone(),
            media_position: self.cached_media.position,
            media_title: self.cached_media.title.clone(),
            media_artist: self.cached_media.artist.clone(),
            media_playing: self.cached_media.playing,
            has_media_session: self.cached_media.has_session,
        }
    }
}

fn is_call_window(app: &str, title: &str) -> bool {
    if title.contains("zoom meeting")
        || title.contains("zoom workplace")
        || title.contains("google meet")
        || title.contains("meet.google.com")
        || title.contains("телемост")
        || title.contains("telemost")
        || title.contains("контур.толк")
        || title.contains("jitsi meet")
        || title.contains("whereby")
        || title.contains("webex")
    {
        return true;
    }
    if app.contains("zoom") && (title.contains("meeting") || title.contains("конференц")) {
        return true;
    }
    if (app.contains("teams") || app.contains("skype"))
        && (title.contains("call") || title.contains("meeting") || title.contains("звонок") || title.contains("собрание"))
    {
        return true;
    }
    false
}

#[cfg(windows)]
fn to_wide_str(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

#[cfg(windows)]
fn read_reg_qword(hkey: HKEY, name: &str) -> Option<u64> {
    let wname = to_wide_str(name);
    let mut buf = [0u8; 8];
    let mut len = 8u32;
    let mut kind = REG_QWORD;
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
            && kind == REG_QWORD
            && len == 8
        {
            Some(u64::from_le_bytes(buf))
        } else {
            None
        }
    }
}

#[cfg(windows)]
fn check_mic_consent_branch(subkey_path: &str) -> bool {
    let wpath = to_wide_str(subkey_path);
    let mut root = HKEY::default();
    unsafe {
        if RegOpenKeyExW(
            HKEY_CURRENT_USER,
            PCWSTR(wpath.as_ptr()),
            0,
            KEY_ENUMERATE_SUB_KEYS | KEY_READ,
            &mut root,
        )
        .is_err()
        {
            return false;
        }
        let mut active_call = false;
        let mut idx = 0u32;
        loop {
            let mut name_buf = [0u16; 512];
            let mut name_len = name_buf.len() as u32;
            let st = RegEnumKeyExW(
                root,
                idx,
                PWSTR(name_buf.as_mut_ptr()),
                &mut name_len,
                None,
                PWSTR::null(),
                None,
                None,
            );
            if st == ERROR_NO_MORE_ITEMS {
                break;
            }
            idx += 1;
            if !st.is_ok() || name_len == 0 {
                if idx > 500 {
                    break;
                }
                continue;
            }
            let child_name = String::from_utf16_lossy(&name_buf[..name_len as usize]);
            let low = child_name.to_lowercase();
            // Skip non-call audio tools/recorders & container branch
            if low == "nonpackaged"
                || low.contains("obs64")
                || low.contains("obs32")
                || low.contains("audacity")
                || low.contains("voicemod")
                || low.contains("nvidia")
                || low.contains("soundrecorder")
                || low.contains("krisp")
            {
                continue;
            }
            // Only treat known comms/browser/call apps using mic as an active call
            let looks_like_call_app = low.contains("discord")
                || low.contains("zoom")
                || low.contains("teams")
                || low.contains("telegram")
                || low.contains("skype")
                || low.contains("slack")
                || low.contains("whatsapp")
                || low.contains("viber")
                || low.contains("webex")
                || low.contains("chrome")
                || low.contains("msedge")
                || low.contains("firefox")
                || low.contains("brave")
                || low.contains("opera")
                || low.contains("yandex");
            if !looks_like_call_app {
                continue;
            }

            let child_full = format!("{subkey_path}\\{child_name}");
            let wchild = to_wide_str(&child_full);
            let mut child_key = HKEY::default();
            if RegOpenKeyExW(HKEY_CURRENT_USER, PCWSTR(wchild.as_ptr()), 0, KEY_READ, &mut child_key)
                .is_ok()
            {
                let start = read_reg_qword(child_key, "LastUsedTimeStart").unwrap_or(0);
                let stop = read_reg_qword(child_key, "LastUsedTimeStop").unwrap_or(1);
                let _ = RegCloseKey(child_key);
                if start > 0 && stop == 0 {
                    active_call = true;
                    break;
                }
            }
            if idx > 500 {
                break;
            }
        }
        let _ = RegCloseKey(root);
        active_call
    }
}

/// Checks Windows 11 microphone ConsentStore to detect active voice/video calls even in background.
#[cfg(windows)]
fn is_call_mic_active() -> bool {
    const BASE: &str =
        "Software\\Microsoft\\Windows\\CurrentVersion\\CapabilityAccessManager\\ConsentStore\\microphone";
    const NON_PACKAGED: &str =
        "Software\\Microsoft\\Windows\\CurrentVersion\\CapabilityAccessManager\\ConsentStore\\microphone\\NonPackaged";
    check_mic_consent_branch(NON_PACKAGED) || check_mic_consent_branch(BASE)
}

#[cfg(windows)]
fn query_recycle_bin_count() -> Option<i64> {
    let mut info = SHQUERYRBINFO {
        cbSize: std::mem::size_of::<SHQUERYRBINFO>() as u32,
        i64Size: 0,
        i64NumItems: 0,
    };
    unsafe {
        if SHQueryRecycleBinW(PCWSTR::null(), &mut info).is_ok() {
            Some(info.i64NumItems)
        } else {
            None
        }
    }
}

/// Returns `true` when an SMTC title looks like a raw browser URL (e.g. a paused GitHub tab).
fn is_raw_url_title(title: &str) -> bool {
    let t = title.trim().to_ascii_lowercase();
    t.starts_with("http://") || t.starts_with("https://")
}

/// Decides whether a paused SMTC session should be ignored so stale paused browser tabs
/// (raw URLs or sessions never seen `Playing` during this run) never pop up the Mini-Player.
fn should_ignore_paused_media(title: &str, seen_playing: bool) -> bool {
    is_raw_url_title(title) || !seen_playing
}

fn media_session_key(source_app: &str, title: &str) -> String {
    format!("{}|{}", source_app.trim().to_ascii_lowercase(), title.trim())
}

#[cfg(windows)]
fn query_playing_media_cached(
    mgr_slot: &mut Option<GlobalSystemMediaTransportControlsSessionManager>,
    seen_playing: &mut HashSet<String>,
    cache: &mut SmtcCache,
    force_props_refresh: bool,
) -> MediaInfo {
    if mgr_slot.is_none() {
        *mgr_slot = GlobalSystemMediaTransportControlsSessionManager::RequestAsync()
            .ok()
            .and_then(|op| op.get().ok());
    }
    let Some(manager) = mgr_slot.as_ref() else {
        return MediaInfo::default();
    };

    let mut fallback_paused: Option<MediaInfo> = None;

    // Prefer the current session; fall back to scanning other sessions for any Playing session.
    // Never inspect the current session twice!
    let cur_res = manager.GetCurrentSession();
    let sessions_res = manager.GetSessions();
    if cur_res.is_err() && sessions_res.is_err() {
        // Manager handle went stale (e.g. Shell restart) — re-request on next poll.
        *mgr_slot = None;
        *cache = SmtcCache::default();
        return MediaInfo::default();
    }

    let mut current_source_app: Option<String> = None;
    if let Ok(session) = cur_res {
        current_source_app = session
            .SourceAppUserModelId()
            .ok()
            .map(|s| s.to_string_lossy());
        if let Some(info) = inspect_media_session(&session, cache, force_props_refresh, false) {
            let key = media_session_key(&info.source_app, &info.title);
            if info.playing {
                if seen_playing.len() >= 64 {
                    seen_playing.clear();
                }
                seen_playing.insert(key);
                return info;
            }
            if !info.title.is_empty()
                && !should_ignore_paused_media(&info.title, seen_playing.contains(&key))
            {
                fallback_paused = Some(info);
            }
        }
    }

    if let Ok(sessions) = sessions_res {
        let count = sessions.Size().unwrap_or(0);
        let mut skipped_current = false;
        for i in 0..count {
            if let Ok(session) = sessions.GetAt(i) {
                let is_playing = session
                    .GetPlaybackInfo()
                    .ok()
                    .and_then(|pb| pb.PlaybackStatus().ok())
                    == Some(GlobalSystemMediaTransportControlsSessionPlaybackStatus::Playing);
                // Never skip a Playing session even if its source_app matches a paused current session
                // (e.g. Chrome with one paused tab and one actively playing tab).
                if !is_playing && !skipped_current {
                    if let Some(ref cur_app) = current_source_app {
                        let app = session
                            .SourceAppUserModelId()
                            .map(|s| s.to_string_lossy())
                            .unwrap_or_default();
                        if app.eq_ignore_ascii_case(cur_app) {
                            skipped_current = true;
                            continue;
                        }
                    }
                }
                // Always inspect every Playing session; only inspect paused sessions if no fallback_paused yet.
                let only_playing = fallback_paused.is_some();
                if !is_playing && only_playing {
                    continue;
                }
                if let Some(info) =
                    inspect_media_session(&session, cache, force_props_refresh, only_playing)
                {
                    let key = media_session_key(&info.source_app, &info.title);
                    if info.playing {
                        if seen_playing.len() >= 64 {
                            seen_playing.clear();
                        }
                        seen_playing.insert(key);
                        return info;
                    }
                    if fallback_paused.is_none()
                        && !info.title.is_empty()
                        && !should_ignore_paused_media(&info.title, seen_playing.contains(&key))
                    {
                        fallback_paused = Some(info);
                    }
                }
            }
        }
    }

    fallback_paused.unwrap_or_default()
}

#[cfg(windows)]
fn inspect_media_session(
    session: &windows::Media::Control::GlobalSystemMediaTransportControlsSession,
    cache: &mut SmtcCache,
    force_props_refresh: bool,
    only_playing: bool,
) -> Option<MediaInfo> {
    let pb = session.GetPlaybackInfo().ok()?;
    let status = pb.PlaybackStatus().ok()?;
    let playing = status == GlobalSystemMediaTransportControlsSessionPlaybackStatus::Playing;
    let paused = status == GlobalSystemMediaTransportControlsSessionPlaybackStatus::Paused;
    if !playing && (!paused || only_playing) {
        return None;
    }
    let source_app = session
        .SourceAppUserModelId()
        .map(|s| s.to_string_lossy())
        .unwrap_or_default();

    let (position, end_time) = session
        .GetTimelineProperties()
        .map(|tl| {
            let pos = tl.Position().map(|v| v.Duration / 10_000_000).unwrap_or(0);
            let end = tl.EndTime().map(|v| v.Duration / 10_000_000).unwrap_or(0);
            (pos, end)
        })
        .unwrap_or((0, 0));

    let now = Instant::now();
    // Avoid calling TryGetMediaPropertiesAsync().get() every 1.5s when paused or unchanged:
    // that WinRT async call spawns SHCore/MediaControl proxy threads and scatters COM heap objects!
    let (title, artist) = if let Some((t, a)) =
        cache.get_cached(&source_app, playing, end_time, force_props_refresh, now)
    {
        (t.to_string(), a.to_string())
    } else {
        let props = session
            .TryGetMediaPropertiesAsync()
            .ok()
            .and_then(|op| op.get().ok());
        let title = props
            .as_ref()
            .and_then(|p| p.Title().ok())
            .map(|s| s.to_string_lossy())
            .unwrap_or_default();
        let artist = props
            .as_ref()
            .and_then(|p| p.Artist().ok())
            .map(|s| s.to_string_lossy())
            .unwrap_or_default();
        cache.upsert(
            source_app.clone(),
            playing,
            end_time,
            now,
            title.clone(),
            artist.clone(),
        );
        (title, artist)
    };

    Some(MediaInfo {
        position,
        has_session: true,
        playing,
        source_app,
        title,
        artist,
    })
}

static MEDIA_FAST_POLLS: AtomicU8 = AtomicU8::new(0);

pub fn has_pending_media_refresh() -> bool {
    MEDIA_FAST_POLLS.load(Ordering::Acquire) > 0
}

fn request_media_refresh() {
    MEDIA_FAST_POLLS.store(3, Ordering::Release);
}

fn take_media_refresh_step() -> bool {
    let mut cur = MEDIA_FAST_POLLS.load(Ordering::Acquire);
    while cur > 0 {
        match MEDIA_FAST_POLLS.compare_exchange_weak(
            cur,
            cur - 1,
            Ordering::AcqRel,
            Ordering::Acquire,
        ) {
            Ok(_) => return true,
            Err(next) => cur = next,
        }
    }
    false
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum MediaAction {
    Prev,
    Next,
    TogglePlayPause,
    Play,
    Pause,
}

fn parse_media_action(action: &str) -> Option<MediaAction> {
    match action.trim().to_ascii_lowercase().as_str() {
        "prev" | "previous" => Some(MediaAction::Prev),
        "next" => Some(MediaAction::Next),
        "toggle" | "play_pause" | "playpause" => Some(MediaAction::TogglePlayPause),
        "play" => Some(MediaAction::Play),
        "pause" => Some(MediaAction::Pause),
        _ => None,
    }
}

#[cfg(windows)]
fn select_control_session(
    manager: &GlobalSystemMediaTransportControlsSessionManager,
) -> Option<windows::Media::Control::GlobalSystemMediaTransportControlsSession> {
    // Match `query_playing_media()` priority so buttons always control the session shown in the UI:
    // 1) Playing current session, 2) Any playing session,
    // 3) Paused current/other session with non-empty title,
    // 4) Any paused session, 5) Current or first available session.
    let mut fallback_paused_titled = None;
    let mut fallback_paused = None;
    let mut fallback_any = None;
    let mut tmp_cache = SmtcCache::default();

    if let Ok(session) = manager.GetCurrentSession() {
        if let Some(info) = inspect_media_session(&session, &mut tmp_cache, true, false) {
            if info.playing {
                return Some(session);
            }
            if !info.title.is_empty() {
                fallback_paused_titled = Some(session);
            } else {
                fallback_paused = Some(session);
            }
        } else {
            fallback_any = Some(session);
        }
    }

    if let Ok(sessions) = manager.GetSessions() {
        let count = sessions.Size().unwrap_or(0);
        for i in 0..count {
            if let Ok(session) = sessions.GetAt(i) {
                if let Some(info) = inspect_media_session(&session, &mut tmp_cache, true, false) {
                    if info.playing {
                        return Some(session);
                    }
                    if fallback_paused_titled.is_none() && !info.title.is_empty() {
                        fallback_paused_titled = Some(session);
                    } else if fallback_paused.is_none() {
                        fallback_paused = Some(session);
                    }
                } else if fallback_any.is_none() {
                    fallback_any = Some(session);
                }
            }
        }
    }

    fallback_paused_titled
        .or(fallback_paused)
        .or(fallback_any)
}

#[cfg(windows)]
fn execute_media_action_blocking(parsed: MediaAction) -> Result<(), String> {
    let op = GlobalSystemMediaTransportControlsSessionManager::RequestAsync()
        .map_err(|e| e.to_string())?;
    let manager = op.get().map_err(|e| e.to_string())?;

    let Some(session) = select_control_session(&manager) else {
        return Err("No active media session".to_string());
    };

    match parsed {
        MediaAction::Prev => {
            let op = session.TrySkipPreviousAsync().map_err(|e| e.to_string())?;
            let _ = op.get();
        }
        MediaAction::Next => {
            let op = session.TrySkipNextAsync().map_err(|e| e.to_string())?;
            let _ = op.get();
        }
        MediaAction::Play => {
            let op = session.TryPlayAsync().map_err(|e| e.to_string())?;
            let _ = op.get();
        }
        MediaAction::Pause => {
            let op = session.TryPauseAsync().map_err(|e| e.to_string())?;
            let _ = op.get();
        }
        MediaAction::TogglePlayPause => {
            let is_playing = session
                .GetPlaybackInfo()
                .ok()
                .and_then(|pb| pb.PlaybackStatus().ok())
                == Some(GlobalSystemMediaTransportControlsSessionPlaybackStatus::Playing);
            let toggled = session
                .TryTogglePlayPauseAsync()
                .ok()
                .and_then(|op| op.get().ok())
                .unwrap_or(false);
            if !toggled {
                // Some players (e.g. Chromium/Electron web media) expose Play/Pause
                // without IsPlayPauseToggleEnabled, so TryTogglePlayPauseAsync returns false.
                let fallback = if is_playing {
                    session.TryPauseAsync()
                } else {
                    session.TryPlayAsync()
                };
                let op = fallback.map_err(|e| e.to_string())?;
                let _ = op.get();
            }
        }
    }

    request_media_refresh();
    Ok(())
}

#[cfg(windows)]
const MAX_IN_FLIGHT_MEDIA_CTRL: usize = 2;
#[cfg(windows)]
static IN_FLIGHT_MEDIA_CTRL: std::sync::atomic::AtomicUsize =
    std::sync::atomic::AtomicUsize::new(0);

#[cfg(windows)]
struct MediaCtrlSlotGuard;

#[cfg(windows)]
impl MediaCtrlSlotGuard {
    fn try_acquire() -> Option<Self> {
        use std::sync::atomic::Ordering;
        let mut cur = IN_FLIGHT_MEDIA_CTRL.load(Ordering::Acquire);
        loop {
            if cur >= MAX_IN_FLIGHT_MEDIA_CTRL {
                return None;
            }
            match IN_FLIGHT_MEDIA_CTRL.compare_exchange_weak(
                cur,
                cur + 1,
                Ordering::AcqRel,
                Ordering::Acquire,
            ) {
                Ok(_) => return Some(Self),
                Err(next) => cur = next,
            }
        }
    }
}

#[cfg(windows)]
impl Drop for MediaCtrlSlotGuard {
    fn drop(&mut self) {
        IN_FLIGHT_MEDIA_CTRL.fetch_sub(1, std::sync::atomic::Ordering::AcqRel);
    }
}

#[cfg(windows)]
struct MediaCtrlComGuard(bool);

#[cfg(windows)]
impl MediaCtrlComGuard {
    fn init_mta() -> Self {
        let owned = unsafe {
            let hr = windows::Win32::System::Com::CoInitializeEx(
                None,
                windows::Win32::System::Com::COINIT_MULTITHREADED,
            );
            hr == windows::Win32::Foundation::S_OK
                || hr == windows::Win32::Foundation::S_FALSE
        };
        Self(owned)
    }
}

#[cfg(windows)]
impl Drop for MediaCtrlComGuard {
    fn drop(&mut self) {
        if self.0 {
            unsafe {
                windows::Win32::System::Com::CoUninitialize();
            }
        }
    }
}

/// Dispatches SMTC media control onto a short-lived worker thread with a brief timeout so
/// WinRT `.get()` never blocks the STA UI thread if a browser media endpoint hangs.
#[cfg(windows)]
pub fn control_media(action: &str) -> Result<(), String> {
    let parsed = parse_media_action(action)
        .ok_or_else(|| format!("Unknown media action: {action}"))?;
    let Some(slot_guard) = MediaCtrlSlotGuard::try_acquire() else {
        return Err("Too many concurrent media control requests".to_string());
    };

    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::Builder::new()
        .name("media-ctrl".into())
        .stack_size(256 * 1024)
        .spawn(move || {
            let _slot = slot_guard;
            let _com = MediaCtrlComGuard::init_mta();
            let res = execute_media_action_blocking(parsed);
            let _ = tx.send(res);
        })
        .map_err(|e| format!("Failed to spawn media control worker: {e}"))?;

    match rx.recv_timeout(Duration::from_millis(120)) {
        Ok(res) => res,
        Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {
            request_media_refresh();
            Ok(())
        }
        Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => {
            Err("Media control worker terminated".to_string())
        }
    }
}

#[cfg(windows)]
fn get_foreground_app() -> (String, String) {
    unsafe {
        let hwnd = GetForegroundWindow();
        if hwnd.0.is_null() {
            return (String::new(), String::new());
        }

        let mut title_buf = [0u16; 512];
        let title_len = GetWindowTextW(hwnd, &mut title_buf);
        let title = if title_len > 0 {
            String::from_utf16_lossy(&title_buf[..title_len as usize])
        } else {
            String::new()
        };

        let mut pid: u32 = 0;
        GetWindowThreadProcessId(hwnd, Some(&mut pid));
        let mut app_name = String::new();

        if pid != 0 {
            if let Ok(handle) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) {
                let mut path_buf = [0u16; 1024];
                let mut size = path_buf.len() as u32;
                if QueryFullProcessImageNameW(
                    handle,
                    PROCESS_NAME_WIN32,
                    PWSTR(path_buf.as_mut_ptr()),
                    &mut size,
                )
                .is_ok()
                {
                    let full = String::from_utf16_lossy(&path_buf[..size as usize]);
                    if let Some(stem) = std::path::Path::new(&full)
                        .file_stem()
                        .and_then(|s| s.to_str())
                    {
                        app_name = stem.to_string();
                    }
                    // The Codex desktop app ships as ChatGPT.exe (window title "ChatGPT");
                    // only its MSIX package folder (OpenAI.Codex_...) identifies it.
                    if full.to_lowercase().contains("\\openai.codex_") {
                        app_name = "Codex".to_string();
                    }
                }
                let _ = CloseHandle(handle);
            }
        }

        (app_name, title)
    }
}

fn is_browser_app(app: &str) -> bool {
    matches!(
        app,
        "safari" | "chrome" | "msedge" | "firefox" | "opera" | "opera_gx" | "brave" | "vivaldi" | "browser" | "arc" | "zen"
    ) || app.contains("chrome")
        || app.contains("msedge")
        || app.contains("firefox")
}

fn is_music_app(app: &str) -> bool {
    const APPS: &[&str] = &[
        "spotify",
        "yandexmusic",
        "yandex.music",
        "applemusic",
        "itunes",
        "aimp",
        "foobar2000",
        "musicbee",
        "winamp",
        "tidal",
        "deezer",
        "ytmdesktop",
        "youtube-music",
        "vk-music",
        "zvuk",
        "audacious",
    ];
    APPS.iter().any(|k| app.contains(k))
}

fn is_music_title(title: &str) -> bool {
    const KEYWORDS: &[&str] = &[
        "youtube music",
        "яндекс музыка",
        "yandex music",
        "spotify",
        "soundcloud",
        "vk музыка",
        "музыка вк",
        "apple music",
        "deezer",
        "tidal",
        "last.fm",
        "bandcamp",
        "lofi",
        "lo-fi",
        "радио",
    ];
    KEYWORDS.iter().any(|k| title.contains(k))
}

fn is_video_app(app: &str) -> bool {
    const APPS: &[&str] = &[
        "vlc",
        "mpv",
        "iina",
        "quicktime",
        "potplayermini",
        "mpc-hc",
        "mpc-be",
        "kmplayer",
        "gom",
        "plex",
        "stremio",
        "kodi",
        "movies",
        "video.ui",
    ];
    APPS.iter().any(|k| app.contains(k))
}

fn is_video_title(title: &str) -> bool {
    if is_music_title(title) {
        return false;
    }
    const KEYWORDS: &[&str] = &[
        "youtube",
        "twitch",
        "netflix",
        "кинопоиск",
        "kinopoisk",
        "vk видео",
        "vk video",
        "rutube",
        "okko",
        "wink",
        "premier",
        "vimeo",
        "tiktok",
        "kick.com",
        "bilibili",
        "crunchyroll",
        "anime",
        "смотреть онлайн",
    ];
    KEYWORDS.iter().any(|k| title.contains(k))
}

fn is_vibecoding_app(app: &str, title: &str) -> bool {
    const APPS: &[&str] = &[
        "antigravity",
        "cursor",
        "windsurf",
        "codex",
        "opencode",
        "kiro",
        "trae",
        "pearai",
        "void",
    ];
    if APPS.iter().any(|k| app.contains(k)) {
        return true;
    }
    const TITLE_KEYWORDS: &[&str] = &[
        "antigravity",
        "codex",
        "opencode",
        "aider",
        "cline",
        "roo code",
        "windsurf",
        "cursor",
        "copilot",
        "v0.dev",
        "lovable",
        "bolt.new",
    ];
    TITLE_KEYWORDS.iter().any(|k| title.contains(k))
}

fn is_coding_app(app: &str) -> bool {
    if matches!(
        app,
        "xcode" | "iterm2" | "terminal" | "warp" | "ghostty" | "kitty" | "android studio"
    ) {
        return true;
    }
    const APPS: &[&str] = &[
        "code",
        "idea64",
        "pycharm64",
        "webstorm64",
        "rider",
        "clion64",
        "goland64",
        "rustrover64",
        "datagrip64",
        "phpstorm64",
        "devenv",
        "zed",
        "sublime_text",
        "notepad++",
        "windowsterminal",
        "wt",
        "powershell",
        "pwsh",
        "cmd",
        "alacritty",
        "wezterm",
        "mintty",
        "neovide",
        "postman",
        "insomnia",
        "docker",
    ];
    APPS.iter().any(|k| app == *k || app.starts_with(k))
}

fn is_gaming_app(app: &str, title: &str) -> bool {
    const APPS: &[&str] = &[
        "steam",
        "epicgameslauncher",
        "riotclient",
        "battle.net",
        "playnite",
        "retroarch",
        "cs2",
        "dota2",
        "valorant",
        "eldenring",
        "cyberpunk2077",
        "witcher3",
        "gta5",
        "r5apex",
        "overwatch",
        "genshinimpact",
        "starrail",
        "helldivers2",
        "bg3",
        "factorio",
        "terraria",
        "stardew",
        "roblox",
        "minecraft",
        "hl2",
        "portal2",
        "hades",
        "hollow_knight",
        "deadcells",
        "balatro",
    ];
    APPS.iter().any(|k| app.contains(k)) || title.contains("minecraft")
}

fn is_chat_app(app: &str) -> bool {
    const APPS: &[&str] = &[
        "telegram",
        "discord",
        "slack",
        "whatsapp",
        "viber",
        "teams",
        "ms-teams",
        "zoom",
        "skype",
        "signal",
        "element",
        "mattermost",
        "messages",
        "facetime",
    ];
    APPS.iter().any(|k| app.contains(k))
}

fn is_reading_app(app: &str, title: &str, is_browser: bool) -> bool {
    const APPS: &[&str] = &[
        "obsidian",
        "notion",
        "winword",
        "excel",
        "powerpnt",
        "acrobat",
        "acrord32",
        "foxit",
        "sumatrapdf",
        "calibre",
        "kindle",
        "figma",
        "onenote",
        "preview",
        "books",
        "pages",
        "numbers",
        "keynote",
        "notes",
    ];
    if APPS.iter().any(|k| app.contains(k)) {
        return true;
    }
    if is_browser {
        const READ_KEYWORDS: &[&str] = &[
            "wikipedia",
            "википедия",
            "habr",
            "хабр",
            "medium",
            "notion",
            "github",
            "docs",
            "documentation",
            "reddit",
            "stackoverflow",
        ];
        return READ_KEYWORDS.iter().any(|k| title.contains(k));
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_media_control_actions() {
        assert_eq!(parse_media_action("prev"), Some(MediaAction::Prev));
        assert_eq!(parse_media_action("previous"), Some(MediaAction::Prev));
        assert_eq!(parse_media_action("next"), Some(MediaAction::Next));
        assert_eq!(
            parse_media_action("play_pause"),
            Some(MediaAction::TogglePlayPause)
        );
        assert_eq!(
            parse_media_action("toggle"),
            Some(MediaAction::TogglePlayPause)
        );
        assert_eq!(
            parse_media_action("PLAY_PAUSE"),
            Some(MediaAction::TogglePlayPause)
        );
        assert_eq!(parse_media_action("play"), Some(MediaAction::Play));
        assert_eq!(parse_media_action("pause"), Some(MediaAction::Pause));
        assert_eq!(parse_media_action("unknown"), None);
    }

    #[test]
    fn ignores_stale_paused_browser_url_sessions() {
        assert!(is_raw_url_title("https://github.com/xikhar/paper"));
        assert!(is_raw_url_title("HTTP://localhost:3000/page"));
        assert!(!is_raw_url_title("Daft Punk - Harder Better Faster Stronger"));

        // Paused raw URL is ALWAYS ignored, even if previously seen
        assert!(should_ignore_paused_media("https://github.com/xikhar/paper", false));
        assert!(should_ignore_paused_media("https://github.com/xikhar/paper", true));

        // Paused normal track never seen Playing in this session is ignored
        assert!(should_ignore_paused_media("Track Name", false));

        // Paused normal track that WAS seen Playing stays available for Play/Resume
        assert!(!should_ignore_paused_media("Track Name", true));
    }

    #[cfg(windows)]
    #[test]
    fn recycle_bin_i_file_counter_counts_only_header_files() {
        let dir = std::env::temp_dir().join(format!(
            "pixel_pal_rb_test_{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("$IABC123.txt"), b"hdr").unwrap();
        std::fs::write(dir.join("$iDEF456.png"), b"hdr").unwrap();
        std::fs::write(dir.join("$RABC123.txt"), b"data").unwrap();
        std::fs::write(dir.join("desktop.ini"), b"ini").unwrap();
        assert_eq!(count_recycle_bin_i_files(&dir), Some(2));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[cfg(windows)]
    #[test]
    fn smtc_cache_keeps_paused_and_playing_sessions_simultaneously() {
        let mut cache = SmtcCache::default();
        let t0 = Instant::now();
        cache.upsert(
            "chrome.exe".into(),
            false,
            180,
            t0,
            "Paused Video".into(),
            "YouTube".into(),
        );
        // Same source_app with an active playing tab must not overwrite the paused tab entry
        cache.upsert(
            "chrome.exe".into(),
            true,
            240,
            t0,
            "Playing Tab".into(),
            "YouTube Music".into(),
        );
        cache.upsert(
            "Spotify.exe".into(),
            true,
            240,
            t0,
            "Playing Track".into(),
            "Artist".into(),
        );

        // All sessions hit cache cleanly within the 4s TTL without thrashing each other
        assert_eq!(
            cache.get_cached("chrome.exe", false, 180, false, t0 + Duration::from_secs(2)),
            Some(("Paused Video", "YouTube"))
        );
        assert_eq!(
            cache.get_cached("chrome.exe", true, 240, false, t0 + Duration::from_secs(2)),
            Some(("Playing Tab", "YouTube Music"))
        );
        assert_eq!(
            cache.get_cached("spotify.exe", true, 240, false, t0 + Duration::from_secs(2)),
            Some(("Playing Track", "Artist"))
        );
        // Track duration change or >=4s elapsed invalidates cache for BOTH playing and paused
        assert_eq!(
            cache.get_cached("spotify.exe", true, 300, false, t0 + Duration::from_secs(2)),
            None
        );
        assert_eq!(
            cache.get_cached("spotify.exe", true, 240, false, t0 + Duration::from_secs(4)),
            None
        );
        assert_eq!(
            cache.get_cached("chrome.exe", false, 360, false, t0 + Duration::from_secs(2)),
            None
        );
        assert_eq!(
            cache.get_cached("chrome.exe", false, 180, false, t0 + Duration::from_secs(4)),
            None
        );
    }

    #[cfg(windows)]
    #[test]
    fn current_user_sid_string_returns_valid_windows_sid() {
        let sid = current_user_sid_string().expect("current process user SID");
        assert!(
            sid.starts_with("S-1-"),
            "expected Windows SID starting with S-1-, got {sid}"
        );
    }

    #[cfg(windows)]
    #[test]
    fn media_ctrl_slot_guard_caps_concurrency() {
        let g1 = MediaCtrlSlotGuard::try_acquire().expect("slot 1");
        let g2 = MediaCtrlSlotGuard::try_acquire().expect("slot 2");
        assert!(
            MediaCtrlSlotGuard::try_acquire().is_none(),
            "must cap concurrent media-ctrl workers at MAX_IN_FLIGHT_MEDIA_CTRL"
        );
        drop(g1);
        let g3 = MediaCtrlSlotGuard::try_acquire().expect("slot freed after drop");
        drop(g2);
        drop(g3);
    }
}

#[cfg(target_os = "macos")]
include!("macos/activity.rs");
