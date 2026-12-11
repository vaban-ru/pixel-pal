use serde::Serialize;
use std::time::{Duration, Instant};
use windows::core::{PCWSTR, PWSTR};
use windows::Media::Control::{
    GlobalSystemMediaTransportControlsSessionManager,
    GlobalSystemMediaTransportControlsSessionPlaybackStatus,
};
use windows::Win32::Foundation::{CloseHandle, ERROR_NO_MORE_ITEMS};
use windows::Win32::System::Registry::{
    RegCloseKey, RegEnumKeyExW, RegOpenKeyExW, RegQueryValueExW, HKEY, HKEY_CURRENT_USER,
    KEY_ENUMERATE_SUB_KEYS, KEY_READ, REG_QWORD,
};
use windows::Win32::System::Threading::{
    OpenProcess, QueryFullProcessImageNameW, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION,
};
use windows::Win32::UI::Input::KeyboardAndMouse::GetAsyncKeyState;
use windows::Win32::UI::Shell::{SHQueryRecycleBinW, SHQUERYRBINFO};
use windows::Win32::UI::WindowsAndMessaging::{
    GetForegroundWindow, GetWindowTextW, GetWindowThreadProcessId,
};

#[derive(Clone, Debug, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct ActivityPayload {
    pub activity: String,
    pub is_typing: bool,
    pub is_music: bool,
    pub is_watching: bool,
    pub is_cleaning: bool,
    pub is_in_call: bool,
    pub app_name: String,
    pub window_title: String,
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

#[derive(Clone, Debug, Default)]
struct MediaInfo {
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

pub struct ActivityTracker {
    prev_keys: Vec<bool>,
    last_keypress: Option<Instant>,
    typing_started_at: Option<Instant>,
    session_start: Option<Instant>,
    session_last: Option<Instant>,
    session_keys: u32,
    finished_session: Option<TypingSession>,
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
        let initial_items = query_recycle_bin_count();
        Self {
            prev_keys: vec![false; TYPING_VKS.len()],
            last_keypress: None,
            typing_started_at: None,
            session_start: None,
            session_last: None,
            session_keys: 0,
            finished_session: None,
            last_recycle_items: initial_items,
            cleaning_until: None,
            cached_media: MediaInfo::default(),
            last_media_poll: Instant::now() - Duration::from_secs(10),
            last_recycle_poll: Instant::now() - Duration::from_secs(10),
            cached_mic_in_call: false,
            last_mic_poll: Instant::now() - Duration::from_secs(10),
        }
    }

    /// Call every ~50ms to detect key press edges cleanly without hooks or keylogging.
    pub fn poll_keyboard(&mut self) {
        let mut pressed_now = false;
        let mut presses: u32 = 0;
        unsafe {
            for (idx, &vk) in TYPING_VKS.iter().enumerate() {
                let is_down = (GetAsyncKeyState(vk) as u16 & 0x8000) != 0;
                if is_down && !self.prev_keys[idx] {
                    pressed_now = true;
                    presses += 1;
                }
                self.prev_keys[idx] = is_down;
            }
        }
        let now = Instant::now();
        // Close the speed-measurement session after a pause.
        if let (Some(start), Some(last)) = (self.session_start, self.session_last) {
            if now.duration_since(last) > TYPING_SESSION_GAP {
                let dur = last.duration_since(start);
                if dur >= TYPING_SESSION_MIN && self.session_keys >= 20 {
                    self.finished_session = Some(TypingSession {
                        keys: self.session_keys,
                        duration_ms: dur.as_millis() as u64,
                    });
                }
                self.session_start = None;
                self.session_last = None;
                self.session_keys = 0;
            }
        }
        if pressed_now {
            if self.session_start.is_none() {
                self.session_start = Some(now);
            }
            self.session_last = Some(now);
            self.session_keys = self.session_keys.saturating_add(presses);

            let continuing = self
                .last_keypress
                .map(|prev| now.duration_since(prev) <= Duration::from_millis(1800))
                .unwrap_or(false);
            if !continuing || self.typing_started_at.is_none() {
                self.typing_started_at = Some(now);
            }
            self.last_keypress = Some(now);
        }
    }

    /// Returns a typing burst that just ended (>=10s), if any.
    pub fn take_typing_session(&mut self) -> Option<TypingSession> {
        self.finished_session.take()
    }

    /// Evaluate current user activity snapshot (call every ~300-500ms).
    pub fn sample(&mut self) -> ActivityPayload {
        let now = Instant::now();

        // 1. Recycle bin check (~every 1.2s)
        if now.duration_since(self.last_recycle_poll) >= Duration::from_millis(1200) {
            self.last_recycle_poll = now;
            if let Some(count) = query_recycle_bin_count() {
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

        // 2. Windows Media (SMTC) check (~every 1.5s)
        if now.duration_since(self.last_media_poll) >= Duration::from_millis(1500) {
            self.last_media_poll = now;
            self.cached_media = query_playing_media();
        }

        // 3. Active call / microphone check (~every 2.0s)
        if now.duration_since(self.last_mic_poll) >= Duration::from_millis(2000) {
            self.last_mic_poll = now;
            self.cached_mic_in_call = is_call_mic_active();
        }

        let recently_pressed = self
            .last_keypress
            .map(|t| now.duration_since(t) <= Duration::from_millis(1800))
            .unwrap_or(false);
        if !recently_pressed {
            self.typing_started_at = None;
        }
        // Only trigger typing animation after 2+ seconds of sustained typing!
        let is_typing = recently_pressed
            && self
                .typing_started_at
                .map(|start| now.duration_since(start) >= Duration::from_secs(2))
                .unwrap_or(false);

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
            is_music,
            is_watching,
            is_cleaning,
            is_in_call,
            app_name,
            window_title,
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

fn to_wide_str(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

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
            && len == 8
        {
            Some(u64::from_le_bytes(buf))
        } else {
            None
        }
    }
}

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
fn is_call_mic_active() -> bool {
    const BASE: &str =
        "Software\\Microsoft\\Windows\\CurrentVersion\\CapabilityAccessManager\\ConsentStore\\microphone";
    const NON_PACKAGED: &str =
        "Software\\Microsoft\\Windows\\CurrentVersion\\CapabilityAccessManager\\ConsentStore\\microphone\\NonPackaged";
    check_mic_consent_branch(NON_PACKAGED) || check_mic_consent_branch(BASE)
}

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

fn query_playing_media() -> MediaInfo {
    let Ok(op) = GlobalSystemMediaTransportControlsSessionManager::RequestAsync() else {
        return MediaInfo::default();
    };
    let Ok(manager) = op.get() else {
        return MediaInfo::default();
    };

    let mut fallback_paused: Option<MediaInfo> = None;

    // Prefer the current session; fall back to scanning all sessions for any Playing session
    if let Ok(session) = manager.GetCurrentSession() {
        if let Some(info) = inspect_media_session(&session) {
            if info.playing {
                return info;
            }
            if !info.title.is_empty() {
                fallback_paused = Some(info);
            }
        }
    }

    if let Ok(sessions) = manager.GetSessions() {
        let count = sessions.Size().unwrap_or(0);
        for i in 0..count {
            if let Ok(session) = sessions.GetAt(i) {
                if let Some(info) = inspect_media_session(&session) {
                    if info.playing {
                        return info;
                    }
                    if fallback_paused.is_none() && !info.title.is_empty() {
                        fallback_paused = Some(info);
                    }
                }
            }
        }
    }

    fallback_paused.unwrap_or_default()
}

fn inspect_media_session(
    session: &windows::Media::Control::GlobalSystemMediaTransportControlsSession,
) -> Option<MediaInfo> {
    let pb = session.GetPlaybackInfo().ok()?;
    let status = pb.PlaybackStatus().ok()?;
    let playing = status == GlobalSystemMediaTransportControlsSessionPlaybackStatus::Playing;
    let paused = status == GlobalSystemMediaTransportControlsSessionPlaybackStatus::Paused;
    if !playing && !paused {
        return None;
    }
    let source_app = session
        .SourceAppUserModelId()
        .map(|s| s.to_string_lossy())
        .unwrap_or_default();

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

    Some(MediaInfo {
        has_session: true,
        playing,
        source_app,
        title,
        artist,
    })
}

pub fn control_media(action: &str) -> Result<(), String> {
    let op = GlobalSystemMediaTransportControlsSessionManager::RequestAsync()
        .map_err(|e| e.to_string())?;
    let manager = op.get().map_err(|e| e.to_string())?;

    // Find playing session first, else current session, else first available session
    let mut target = manager.GetCurrentSession().ok();
    if let Ok(sessions) = manager.GetSessions() {
        let count = sessions.Size().unwrap_or(0);
        for i in 0..count {
            if let Ok(s) = sessions.GetAt(i) {
                if let Ok(pb) = s.GetPlaybackInfo() {
                    if pb.PlaybackStatus().ok()
                        == Some(GlobalSystemMediaTransportControlsSessionPlaybackStatus::Playing)
                    {
                        target = Some(s);
                        break;
                    }
                }
                if target.is_none() {
                    target = Some(s);
                }
            }
        }
    }

    let Some(session) = target else {
        return Err("No active media session".to_string());
    };

    match action {
        "prev" => {
            let op = session.TrySkipPreviousAsync().map_err(|e| e.to_string())?;
            let _ = op.get();
        }
        "next" => {
            let op = session.TrySkipNextAsync().map_err(|e| e.to_string())?;
            let _ = op.get();
        }
        "toggle" => {
            let op = session.TryTogglePlayPauseAsync().map_err(|e| e.to_string())?;
            let _ = op.get();
        }
        _ => return Err(format!("Unknown media action: {action}")),
    }
    Ok(())
}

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
        "chrome" | "msedge" | "firefox" | "opera" | "opera_gx" | "brave" | "vivaldi" | "browser" | "arc" | "zen"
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
        "claude",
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
        "claude code",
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
