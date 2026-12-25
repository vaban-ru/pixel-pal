use std::path::PathBuf;
use std::sync::atomic::AtomicIsize;
#[cfg(windows)]
use std::sync::atomic::Ordering;
use std::sync::{mpsc, Arc};
#[cfg(windows)]
use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
#[cfg(windows)]
use windows::Win32::UI::WindowsAndMessaging::{PostMessageW, WM_APP};

use crate::activity::{ActivityPayload, TypingSession};
use crate::audio_beat::AudioBeatPayload;
use crate::notifications::WinNotification;
use crate::remote_display::RemoteCommand;
use crate::storage::{AchievementsData, AppSettings};
use crate::sys_monitor::SysMetricsPayload;
use crate::updater::UpdateInfo;
use crate::watcher::{
    ClipboardHistoryPayload, ClipboardReactionPayload, SystemEventPayload, WatcherDonePayload,
    WatcherStatusPayload,
};

#[cfg(windows)]
pub const WM_APP_EVENT: u32 = WM_APP + 1;
#[cfg(windows)]
pub const WM_APP_TRAY: u32 = WM_APP + 2;

#[derive(Debug, Clone)]
#[allow(clippy::large_enum_variant)]
pub enum AppEvent {
    ActivityChanged(ActivityPayload),
    TypingSession(TypingSession),
    AudioBeat(AudioBeatPayload),
    WinNotification(WinNotification),
    WatcherStatus(WatcherStatusPayload),
    WatcherDone(WatcherDonePayload),
    ClipboardReaction(ClipboardReactionPayload),
    ClipboardHistoryAdd(ClipboardHistoryPayload),
    SystemEvent(SystemEventPayload),
    SysMetrics(SysMetricsPayload),
    SettingsUpdated(AppSettings),
    SkinsUpdated,
    /// The pet saved and switched to this skin id itself (dropped file or its undo).
    SkinActivated(String),
    AchievementsUpdated(AchievementsData),
    OpenSettings(Option<String>),
    TriggerTestBreak { escalated: bool },
    TriggerTestNotification,
    ResetBreakTimer,
    ToggleAwayBreak,
    ResetWindowPosition,
    TakeScreenshot { full: bool },
    #[cfg(target_os = "macos")]
    CaptureFailed,
    #[cfg(target_os = "macos")]
    UpdateFailed(String),
    ScreenshotDone { saved: bool },
    FilesDropped(Vec<PathBuf>),
    ConfirmTrash(Vec<PathBuf>),
    TrashCompleted { first_name: String, result: Result<usize, String> },
    FileFeedback(String, bool),
    UpdateAvailable(UpdateInfo),
    RemoteCommand(RemoteCommand),
    SmokeLogOffSchedule,
    SmokePromptTrigger,
    SmokeStateChanged,
    CopyDailyCard,
    Quit,
}

#[derive(Clone)]
pub struct EventBus {
    tx: mpsc::Sender<AppEvent>,
    hwnd: Arc<AtomicIsize>,
}

impl EventBus {
    pub fn new() -> (Self, mpsc::Receiver<AppEvent>) {
        let (tx, rx) = mpsc::channel();
        (
            Self {
                tx,
                hwnd: Arc::new(AtomicIsize::new(0)),
            },
            rx,
        )
    }

    #[cfg(target_os = "macos")]
    pub fn main_hwnd(&self) {}

    #[cfg(windows)]
    pub fn main_hwnd(&self) -> HWND {
        HWND(self.hwnd.load(Ordering::Acquire) as _)
    }

    #[cfg(windows)]
    pub fn bind_hwnd(&self, hwnd: HWND) {
        self.hwnd.store(hwnd.0 as isize, Ordering::Release);
    }

    pub fn send(&self, ev: AppEvent) {
        let _ = self.tx.send(ev);
        #[cfg(windows)]
        let h = self.hwnd.load(Ordering::Acquire);
        #[cfg(windows)]
        if h != 0 {
            unsafe {
                let _ = PostMessageW(HWND(h as _), WM_APP_EVENT, WPARAM(0), LPARAM(0));
            }
        }
    }
}
