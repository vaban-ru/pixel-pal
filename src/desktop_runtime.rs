use crate::{
    activity,
    companion::{CompanionState, HubTab},
    events::{AppEvent, EventBus},
    skin_engine,
};
use std::time::Duration;
fn parse_cli_settings_arg() -> Option<Option<String>> {
    for arg in std::env::args().skip(1) {
        if arg == "--settings" {
            return Some(None);
        }
        if let Some(tab) = arg.strip_prefix("--settings=") {
            return Some(Some(tab.to_string()));
        }
    }
    None
}

pub fn parse_cli_hub_arg() -> Option<HubTab> {
    for arg in std::env::args().skip(1) {
        if arg == "--open-hub" || arg == "--open-hub=notifs" {
            return Some(HubTab::Notifs);
        }
        if let Some(tab) = arg.strip_prefix("--open-hub=") {
            return Some(match tab {
                "clip" => HubTab::Clip,
                "stats" => HubTab::Stats,
                "typing" => HubTab::Typing,
                _ => HubTab::Notifs,
            });
        }
    }
    None
}

pub fn dispatch_cli(bus: &EventBus) {
    if let Some(tab_opt) = parse_cli_settings_arg() {
        bus.send(AppEvent::OpenSettings(tab_opt));
    }
    if std::env::args().any(|a| a == "--screenshot") {
        bus.send(AppEvent::TakeScreenshot { full: false });
    }
    if std::env::args().any(|a| a == "--screenshot-full") {
        bus.send(AppEvent::TakeScreenshot { full: true });
    }
}

pub fn spawn_activity_monitor(bus: EventBus) {
    let _ = std::thread::Builder::new()
        .name("activity-mon".into())
        .stack_size(512 * 1024)
        .spawn(move || {
            #[cfg(windows)]
            struct ComGuard(bool);
            #[cfg(windows)]
            impl Drop for ComGuard {
                fn drop(&mut self) {
                    if self.0 {
                        unsafe {
                            windows::Win32::System::Com::CoUninitialize();
                        }
                    }
                }
            }
            #[cfg(windows)]
            let _com_guard = unsafe {
                let hr = windows::Win32::System::Com::CoInitializeEx(
                    None,
                    windows::Win32::System::Com::COINIT_MULTITHREADED,
                );
                ComGuard(
                    hr == windows::Win32::Foundation::S_OK
                        || hr == windows::Win32::Foundation::S_FALSE,
                )
            };
            let mut tracker = activity::ActivityTracker::new();
            let mut last_activity: Option<activity::ActivityPayload> = None;
            let mut tick = 0u32;
            loop {
                std::thread::sleep(Duration::from_millis(55));
                tick = tick.wrapping_add(1);
                tracker.poll_keyboard();
                if let Some(ts) = tracker.take_typing_session() {
                    bus.send(AppEvent::TypingSession(ts));
                }
                if tick.is_multiple_of(8) || (tick.is_multiple_of(3) && activity::has_pending_media_refresh()) {
                    let payload = tracker.sample();
                    if last_activity.as_ref() != Some(&payload) {
                        last_activity = Some(payload.clone());
                        bus.send(AppEvent::ActivityChanged(payload));
                    }
                }
            }
        });
}

impl CompanionState {
    pub fn frame_interval(&self, finder_fast: bool, radial: &crate::radial_menu::RadialMenuState) -> u32 {
        let glow_anim = self.file_drag_over || (self.drop_glow > 0.001 && self.drop_glow < 0.999);
        let radial_pending = self.hovered_pet && !self.is_radial_active() && self.hover_pet_since.is_some();
        let radial_anim = radial.is_animating(self.is_radial_active());
        

        if cfg!(target_os = "macos") && radial_anim {
            8
        } else if self.flying {
            10
        } else if finder_fast
            || self.dragging
            || self.gravity_dropping
            || glow_anim
            || radial_pending
            || (!cfg!(windows) && radial_anim)
        {
            16
        } else if (self.sleeping || self.settings.dnd) && self.bubbles.is_empty() && !self.hub_open
        {
            120
        } else if self.talk_until.is_some()
            || self.beat_bounce > 0.1
            || self.break_escalated
            || self.active_trick.is_some()
            || self.idle_scene != skin_engine::IdleSceneKind::None
        {
            33
        } else {
            55
        }
    }
}
