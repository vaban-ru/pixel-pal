use std::path::PathBuf;
use std::sync::atomic::{AtomicIsize, Ordering};
use std::sync::{mpsc, Arc};
use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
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

pub const WM_APP_EVENT: u32 = WM_APP + 1;
pub const WM_APP_TRAY: u32 = WM_APP + 2;

#[derive(Debug, Clone)]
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
    AchievementsUpdated(AchievementsData),
    OpenSettings(Option<String>),
    TriggerTestBreak { escalated: bool },
    TriggerTestNotification,
    ResetBreakTimer,
    ToggleAwayBreak,
    SetHotkeyRecording(bool),
    ResetWindowPosition,
    TakeScreenshot { full: bool },
    ScreenshotDone { saved: bool },
    FilesDropped(Vec<PathBuf>),
    UpdateAvailable(UpdateInfo),
    RemoteCommand(RemoteCommand),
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

    pub fn bind_hwnd(&self, hwnd: HWND) {
        self.hwnd.store(hwnd.0 as isize, Ordering::Release);
    }

    pub fn send(&self, ev: AppEvent) {
        let _ = self.tx.send(ev);
        let h = self.hwnd.load(Ordering::Acquire);
        if h != 0 {
            unsafe {
                let _ = PostMessageW(HWND(h as _), WM_APP_EVENT, WPARAM(0), LPARAM(0));
            }
        }
    }
}
