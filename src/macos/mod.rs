use std::ffi::{c_char, CStr};
extern "C" {
    fn pal_string(key: i32) -> *mut c_char;
    fn free(ptr: *mut std::ffi::c_void);
    fn pal_count(kind: i32) -> u32;
    fn pal_mods() -> u32;
    fn pal_scale_at(x: i32, y: i32) -> i32;
    fn pal_cursor_icon(kind: i32);
    fn pal_run();
}
pub fn scale_at(x: i32, y: i32) -> i32 {
    if cfg!(test) {
        1
    } else {
        unsafe { pal_scale_at(x, y) }.clamp(1, 2)
    }
}
pub fn set_cursor(kind: i32) {
    if !cfg!(test) {
        unsafe { pal_cursor_icon(kind) }
    }
}
pub fn string(key: i32) -> String {
    unsafe {
        let p = pal_string(key);
        if p.is_null() {
            return String::new();
        }
        let s = CStr::from_ptr(p).to_string_lossy().into_owned();
        free(p.cast());
        s
    }
}
pub fn local_ips() -> Vec<std::net::Ipv4Addr> {
    string(2)
        .split_whitespace()
        .filter_map(|s| s.parse().ok())
        .collect()
}
pub fn input_counts() -> (u32, bool, bool, bool) {
    // macOS repeats keyDown while held. A physical stroke gives just one
    // keyUp. Use aggregate system counters without installing an event tap.
    #[derive(Clone, Copy)]
    struct Counts {
        down: u32,
        up: u32,
        primary: u32,
        other: u32,
        modified: bool,
    }
    thread_local! {
        static PREV: std::cell::Cell<Option<Counts>> = const { std::cell::Cell::new(None) };
    }
    let now = unsafe {
        Counts {
            down: pal_count(10),
            up: pal_count(11),
            primary: pal_count(1).wrapping_add(pal_count(3)),
            other: pal_count(25),
            modified: pal_mods() & (4 | 8 | 16) != 0, // Control, Option, Command
        }
    };
    let prev = PREV.with(|p| p.replace(Some(now))).unwrap_or(now);
    let releases = now.up.wrapping_sub(prev.up);
    (
        if releases <= 32 { releases } else { 0 },
        now.modified || prev.modified,
        now.down != prev.down || now.other != prev.other,
        now.primary != prev.primary,
    )
}
pub fn run() {
    // Let the previous process release global shortcuts before registration.
    if let Some(pid) = std::env::args()
        .find_map(|s| s.strip_prefix("--updated-from=")?.parse::<i32>().ok())
        .filter(|p| *p > 1)
    {
        extern "C" {
            fn kill(pid: i32, signal: i32) -> i32;
        }
        for _ in 0..100 {
            if unsafe { kill(pid, 0) } != 0 {
                break;
            }
            std::thread::sleep(Duration::from_millis(50));
        }
    }
    unsafe { pal_run() }
}

use crate::{
    companion::{CompanionState, HitAction, HubResizeDir},
    d2d::{D2dContext, LayeredSurface},
    events::{AppEvent, EventBus},
    file_actions,
    radial_menu::{RadialAction, RadialMenuState},
    remote_display::{self, RemoteCommand, RemoteServerHandle},
    screenshot, settings_ui, skin_engine,
    storage::{self, AppSettings},
    win_monitor::{self, MonitorWorkArea},
};
use std::{
    cell::RefCell,
    sync::{atomic::AtomicBool, mpsc::Receiver, Arc, Mutex},
    time::{Duration, Instant},
};
fn fnv1a_64(bytes: &[u8]) -> u64 {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for &b in bytes {
        h ^= b as u64;
        h = h.wrapping_mul(0x0000_0100_0000_01b3);
    }
    h
}

thread_local! {static APP:RefCell<Option<Desktop>>=const{RefCell::new(None)};}
struct Desktop {
    pet: CompanionState,
    ctx: D2dContext,
    main: LayeredSurface,
    hud: LayeredSurface,
    menu: LayeredSurface,
    radial: RadialMenuState,
    finder: crate::cursor_finder::Finder,
    rx: Receiver<AppEvent>,
    shared: Arc<Mutex<AppSettings>>,
    remote: RemoteServerHandle,
    last_remote_hub_hash: u64,
    preview: Arc<AtomicBool>,
    force: Arc<AtomicBool>,
    last: Instant,
    heartbeat: Instant,
    hidden: bool,
    interactive: bool,
    last_cursor: i32,
}
impl Desktop {
    fn new() -> Result<Self, String> {
        let mut s = storage::load_settings();
        if s.remote_display_token.is_empty() {
            s.remote_display_token = remote_display::generate_token();
            storage::save_settings_file(&s)?;
        }
        if std::env::args().any(|a| a == "--show-hud") {
            s.sys_monitor_enabled = true;
        }
        let fallback = screenshot::register_startup((), &mut s);
        if fallback {
            storage::save_settings_file(&s)?;
        }
        let (bus, rx) = EventBus::new();
        let mut pet = CompanionState::new(bus.clone(), s.clone(), storage::load_achievements(), 1.);
        let wa = win_monitor::area(s.pos_x.unwrap_or(0), s.pos_y.unwrap_or(0));
        pet.last_wa = wa;
        let (min_x, max_x, min_y, _) = pet.drag_bounds(wa);
        let max_y = (wa.work.y + wa.work.h - pet.win_h + 16).max(min_y);
        pet.win_x = s
            .pos_x
            .unwrap_or(wa.work.x + wa.work.w - pet.win_w - 28)
            .clamp(min_x, max_x);
        pet.win_y = s
            .pos_y
            .unwrap_or(wa.work.y + wa.work.h - pet.win_h - 10)
            .clamp(min_y, max_y);
        if s.dock_to_taskbar {
            pet.snap_to_taskbar(wa)
        }
        if fallback && !s.dnd {
            let text = crate::i18n::tr(
                pet.lang(),
                "Alt + Shift + R занято. Напоминания открываются по",
                "Alt + Shift + R is busy. Open reminders with",
            );
            pet.show_bubble(crate::companion::BubbleState::personal(format!(
                "{text} {}",
                s.reminder_hotkey.replace('+', " + ")
            )));
        }
        if let Some(tab) = crate::desktop_runtime::parse_cli_hub_arg() {
            pet.bubbles.clear();
            pet.hub_open = true;
            pet.hub_tab = tab;
        }
        let remote = RemoteServerHandle::start(
            bus.clone(),
            s.remote_display_enabled,
            s.remote_display_port,
            s.remote_display_token.clone(),
            pet.compiled_skin.skin.name.clone(),
        );
        remote.set_ios_pwa_enabled(s.ios_pwa_enabled);
        pet.remote_handle = Some(remote.clone());
        pet.remote_hidden = s.remote_display_mode == "phone_only";
        let shared = Arc::new(Mutex::new(s));
        crate::notifications::spawn_notification_watcher(bus.clone(), shared.clone());
        crate::watcher::spawn_watcher(bus.clone(), shared.clone());
        crate::audio_beat::spawn_audio_beat_monitor(bus.clone(), shared.clone());
        let preview = Arc::new(AtomicBool::new(false));
        let force = Arc::new(AtomicBool::new(false));
        crate::sys_monitor::spawn(bus.clone(), shared.clone(), preview.clone(), force.clone());
        crate::desktop_runtime::spawn_activity_monitor(bus.clone());
        crate::desktop_runtime::dispatch_cli(&bus);
        if pet.settings.auto_check_updates {
            std::thread::spawn(move || {
                std::thread::sleep(Duration::from_secs(6));
                if let Ok(update) = crate::updater::check_for_updates() {
                    if update.has_update && update.download_url.is_some() {
                        bus.send(AppEvent::UpdateAvailable(update))
                    }
                }
            });
        }
        let ctx = D2dContext::new()?;
        let scale = scale_at(pet.win_x + pet.win_w / 2, pet.win_y + pet.win_h / 2);
        Ok(Self {
            main: LayeredSurface::new_scaled(&ctx, pet.win_w, pet.win_h, scale)?,
            hud: LayeredSurface::new_scaled(&ctx, 1, 1, scale)?,
            menu: LayeredSurface::new_scaled(&ctx, 1, 1, scale)?,
            ctx,
            pet,
            rx,
            shared,
            remote,
            last_remote_hub_hash: 0,
            preview,
            force,
            radial: Default::default(),
            finder: Default::default(),
            last: Instant::now(),
            heartbeat: Instant::now(),
            hidden: true,
            interactive: false,
            last_cursor: 0,
        })
    }
    fn remote_active(&self) -> bool {
        (self.pet.settings.remote_display_enabled || self.pet.settings.ios_pwa_enabled)
            && self.remote.is_connected()
    }

    fn push_remote_hub_if_changed(&mut self, force: bool) {
        let hub_json = self.pet.build_remote_hub_json();
        let hash = fnv1a_64(hub_json.as_bytes());
        if force || hash != self.last_remote_hub_hash {
            self.last_remote_hub_hash = hash;
            self.remote.push_hub_json(hub_json);
        }
    }

    fn hide_radial(&mut self) {
        self.radial.reset();
        self.pet.hovered_radial = false;
        self.pet.radial_bridge = false;
        LayeredSurface::hide(2);
    }
    fn area(&self) -> MonitorWorkArea {
        self.pet.pet_work_area()
    }
    fn open(&mut self, tab: Option<&str>, files: Option<file_actions::DropMenu>) {
        if tab == Some("quick") {
            self.pet.radial_suppressed = true;
            self.pet.set_hovered_pet(false);
            self.hide_radial();
        } else {
            self.pet.daily_stats.save();
        }
        let c = &self.pet;
        let b = c.pet_screen_bounds();
        settings_ui::open_or_focus(
            c.bus.clone(),
            self.shared.clone(),
            self.preview.clone(),
            self.force.clone(),
            self.remote.clone(),
            c.achievements.clone(),
            c.last_sys_metrics.clone(),
            (b.0, b.3, b.5),
            tab,
            files,
        )
    }
    fn change(&mut self, edit: impl FnOnce(&mut AppSettings)) {
        let mut s = self.pet.settings.clone();
        edit(&mut s);
        s.clamp_fields();
        let _ = storage::save_settings_file(&s);
        *self.shared.lock().unwrap_or_else(|e| e.into_inner()) = s.clone();
        settings_ui::push_dnd(s.dnd);
        settings_ui::push_quick_toggles(s.sys_monitor_enabled, s.dock_to_taskbar);
        self.pet
            .handle_event(AppEvent::SettingsUpdated(s), self.area());
    }
    fn command(&mut self, id: i32) {
        if (1001..=1004).contains(&id) && settings_ui::capture_registered_shortcut(id) {
            return;
        }
        match id {
            1 => self.pet.user_hidden = !self.pet.user_hidden,
            2 => self.open(None, None),
            3 => {
                self.change(|s| s.sys_monitor_enabled = !s.sys_monitor_enabled);
                if self.pet.settings.sys_monitor_enabled {
                    self.force.store(true, std::sync::atomic::Ordering::Relaxed);
                }
            }
            4 => self.change(|s| s.dnd = !s.dnd),
            5 | 1001 | 1002 => {
                self.finder.hide();
                self.hide_radial();
                screenshot::capture(
                    self.pet.bus.clone(),
                    self.pet.lang(),
                    id == 1002,
                    self.pet.settings.hide_on_screenshot,
                )
            }
            6 => self.pet.show_break_bubble(false),
            7 => self
                .pet
                .handle_event(AppEvent::ResetBreakTimer, self.area()),
            8 => self
                .pet
                .handle_event(AppEvent::ResetWindowPosition, self.area()),
            10 => {
                self.pet.radial_suppressed = true;
                self.pet.set_hovered_pet(false);
                self.pet.hover_leave_at = None;
                self.hide_radial();
                self.pet.toggle_away_break();
            }
            11 => self.open(Some("remote"), None),
            12 | 1003 => self.open(Some("quick"), None),
            13 => {
                self.change(|s| s.dock_to_taskbar = !s.dock_to_taskbar);
                if self.pet.settings.dock_to_taskbar {
                    self.radial.side_locked = false;
                } else {
                    self.pet.save_position();
                }
            }
            1004 => self.finder.requested = true,
            _ => {}
        }
        self.pet.needs_redraw = true;
    }
    fn remote_event(&mut self, cmd: RemoteCommand) {
        use RemoteCommand::*;
        let wa = self.area();
        let c = &mut self.pet;
        match cmd {
            ClientConnected { .. } => {
                let wants_hide = match c.settings.remote_display_mode.as_str() {
                    "phone_only" => true,
                    "both" => false,
                    _ => true,
                };
                if !c.is_desktop_hidden() && wants_hide {
                    self.radial.reset();
                    c.hovered_radial = false;
                    c.radial_bridge = false;
                    LayeredSurface::hide(2);
                    c.dragging = false;
                    c.drag_moved = false;
                    c.launch_swipe_out_to_bottom(wa);
                }
                c.refresh_system_volume();
                if c.settings.sys_monitor_enabled {
                    self.force.store(true, std::sync::atomic::Ordering::Relaxed);
                }
                c.render_skin_stage();
                self.remote.push_frame(
                    &c.skin_stage.pixels,
                    crate::skin_engine::STAGE_W as u16,
                    crate::skin_engine::STAGE_H as u16,
                    c.sleeping || c.settings.dnd,
                );
                settings_ui::notify_remote_changed()
            }
            ClientDisconnected => {
                let was_remote_hidden = c.remote_hidden;
                let was_swiping_out = c.swipe_out_active;
                c.remote_hidden = match c.settings.remote_display_mode.as_str() {
                    "phone_only" => true,
                    "both" => false,
                    _ => self.remote.is_connected(),
                };
                if !c.is_desktop_hidden() && (was_remote_hidden || was_swiping_out) {
                    c.launch_swipe_in_from_bottom(wa);
                } else if c.swipe_out_active {
                    c.cancel_flight();
                }
                settings_ui::notify_remote_changed()
            }
            StateChanged => {
                settings_ui::notify_remote_changed();
                return;
            }
            PetTap => c.on_pet_poke(wa),
            PetShake => c.trigger_remote_shake(),
            BubbleClose(i) => {
                if c.bubbles.get(i).and_then(|b| b.alarm()).is_none() {
                    c.handle_hit_action(HitAction::BubbleClose(i))
                }
            }
            BubbleCopy(i) => c.handle_hit_action(HitAction::BubbleCopy(i)),
            BubbleBodyClick(i) => c.handle_hit_action(HitAction::BubbleBodyClick(i)),
            BubbleAction(i, a) => c.handle_hit_action(HitAction::BubbleAction(i, a)),
            MediaControl(m) => {
                let _ = crate::activity::control_media(&m);
            }
            HubRequest => {}
            HubClear(tab) => match tab.as_str() {
                "notifs" => c.notif_history.clear(),
                "clip" => c.clip_history.clear(),
                _ => {}
            },
            HubNotifClick(i) => c.handle_hit_action(HitAction::HubNotifClick(i)),
            HubNotifCopy(i) => c.handle_hit_action(HitAction::HubNotifCopy(i)),
            HubClipCopy(i) => c.handle_hit_action(HitAction::HubClipClick(i)),
            ToggleDnd => self.command(4),
            ToggleAway => self.command(10),
            ResetBreak => self.command(7),
            ToggleSysMonitor => self.command(3),
            SetVolume(level) => {
                if let Ok(v) = crate::sys_volume::set_system_volume(level) {
                    c.apply_volume_state(v);
                } else {
                    c.refresh_system_volume();
                }
            }
            ToggleMute => {
                if let Ok(v) = crate::sys_volume::toggle_system_mute() {
                    c.apply_volume_state(v);
                } else {
                    c.refresh_system_volume();
                }
            }
        }
        self.pet.needs_redraw = true;
        if self.remote_active() {
            self.remote
                .push_state_json(self.pet.build_remote_state_json(), true);
            self.push_remote_hub_if_changed(true);
        }
    }
    fn drain(&mut self) {
        while let Ok(ev) = self.rx.try_recv() {
            match ev {
                AppEvent::OpenSettings(t) => self.open(t.as_deref(), None),
                AppEvent::RemoteCommand(cmd) => self.remote_event(cmd),
                AppEvent::Quit => {
                    extern "C" {
                        fn pal_quit();
                    }
                    unsafe { pal_quit() }
                    return;
                }
                AppEvent::TakeScreenshot { full } => {
                    self.finder.hide();
                    self.hide_radial();
                    screenshot::capture(
                        self.pet.bus.clone(),
                        self.pet.lang(),
                        full,
                        self.pet.settings.hide_on_screenshot,
                    )
                }
                AppEvent::FilesDropped(paths)
                    if self.pet.settings.file_actions && file_actions::use_menu(&paths) =>
                {
                    self.open(
                        Some("quick"),
                        Some(file_actions::DropMenu {
                            paths,
                            lang: self.pet.lang(),
                            trash: self.pet.settings.drop_to_trash,
                            bus: self.pet.bus.clone(),
                        }),
                    )
                }
                mut other => {
                    let mut push_remote = false;
                    match &mut other {
                        AppEvent::SettingsUpdated(s) => {
                            s.pos_x = self.pet.settings.pos_x;
                            s.pos_y = self.pet.settings.pos_y;
                            self.remote.set_enabled(s.remote_display_enabled);
                            self.remote.set_ios_pwa_enabled(s.ios_pwa_enabled);
                            push_remote = true;
                        }
                        AppEvent::SysMetrics(m) => settings_ui::push_sys_metrics(m),
                        AppEvent::AchievementsUpdated(d) => settings_ui::push_achievements(d),
                        AppEvent::SkinsUpdated => settings_ui::reload_skins(),
                        AppEvent::SkinActivated(id) => {
                            self.shared.lock().unwrap_or_else(|e| e.into_inner()).active_skin_id = id.clone();
                            settings_ui::set_active_skin(id);
                        }
                        AppEvent::SmokeStateChanged => {
                            let mut s = self.shared.lock().unwrap_or_else(|e| e.into_inner());
                            s.smoke_timer_enabled = self.pet.settings.smoke_timer_enabled;
                            s.smoke_prompt_answered = self.pet.settings.smoke_prompt_answered;
                            s.smoke_daily_limit = self.pet.settings.smoke_daily_limit;
                            s.smoke_wake_hour = self.pet.settings.smoke_wake_hour;
                            s.smoke_sleep_hour = self.pet.settings.smoke_sleep_hour;
                            drop(s);
                            settings_ui::push_smoke_settings(
                                self.pet.settings.smoke_timer_enabled,
                                self.pet.settings.smoke_prompt_answered,
                                self.pet.settings.smoke_daily_limit,
                                self.pet.settings.smoke_wake_hour,
                                self.pet.settings.smoke_sleep_hour,
                            );
                        }
                        _ => {}
                    }
                    self.pet.handle_event(other, self.area());
                    if push_remote && self.remote_active() {
                        self.remote
                            .push_state_json(self.pet.build_remote_state_json(), true);
                        self.push_remote_hub_if_changed(true);
                    }
                }
            }
        }
    }
    fn hit(&self, p: (i32, i32)) -> Option<HitAction> {
        let c = &self.pet;
        if c.swipe_out_active {
            return None;
        }
        c.hit_zones
            .iter()
            .rev()
            .find(|z| {
                z.rect
                    .contains((p.0 - c.main_surface_x()) as f32, (p.1 - c.win_y) as f32)
            })
            .map(|z| z.action.clone())
    }
    fn mouse(&mut self, kind: i32, delta: f32) {
        let p = win_monitor::get_cursor_pos();
        let hit = self.hit(p);
        let wa = self.area();
        let r = &mut self.radial;
        let action = r
            .hit_test((p.0 - r.win_x) as f32, (p.1 - r.win_y) as f32)
            .filter(|_| r.progress > 0.1);
        let c = &mut self.pet;
        match kind {
            1 if action.is_some() => r.pressed_action = action,
            1 => match hit {
                Some(HitAction::PetBody) => {
                    c.note_companion_click_down(Instant::now());
                    r.reset();
                    c.hovered_radial = false;
                    c.radial_bridge = false;
                    LayeredSurface::hide(2);
                    c.dragging = true;
                    c.drag_moved = false;
                    c.drag_dizzy_triggered = false;
                    c.cancel_flight();
                    c.gravity_dropping = false;
                    c.drag_start_cursor = p;
                    c.drag_start_win = (c.win_x, c.win_y);
                    c.drag_samples.clear();
                    c.drag_samples.push_back((Instant::now(), p.0, p.1));
                    c.shake_accum = 0.;
                }
                Some(HitAction::HubResize(d)) => {
                    c.note_companion_click_down(Instant::now());
                    c.hub_resizing = Some(d);
                    c.hub_resize_start_cursor = p;
                    c.hub_resize_start_size = c
                        .hub_rect
                        .map(|r| (r.w as u32, r.h as u32))
                        .unwrap_or((270, 220));
                }
                Some(a) => {
                    if !matches!(a, HitAction::HubSettings | HitAction::HubNotifClick(_)) {
                        c.note_companion_click_down(Instant::now());
                    }
                    c.handle_hit_action(a);
                }
                None => {}
            },
            2 => {
                c.pointer_motion(p);
            }
            3 if r.pressed_action.is_some() => {
                if let Some(a) = r.release(action) {
                    self.command(match a {
                        RadialAction::Screenshot => 5,
                        RadialAction::ToggleMonitor => 3,
                        RadialAction::ToggleDock => 13,
                        RadialAction::AwayBreak => 10,
                        RadialAction::Reminder => 12,
                    })
                }
            }
            3 if c.hub_resizing.take().is_some() => {
                c.note_companion_click_up(Instant::now());
                let _ = storage::save_settings_file(&c.settings);
                *self.shared.lock().unwrap_or_else(|e| e.into_inner()) = c.settings.clone();
            }
            3 if c.dragging => {
                c.dragging = false;
                let had_moved = c.drag_moved;
                c.drag_moved = false;
                if had_moved {
                    c.clear_companion_click_suppress();
                    c.finish_drag(wa)
                } else {
                    c.note_companion_click_up(Instant::now());
                    c.radial_suppressed = true;
                    c.set_hovered_pet(false);
                    c.hovered_radial = false;
                    c.radial_bridge = false;
                    c.hover_leave_at = None;
                    r.reset();
                    LayeredSurface::hide(2);
                    c.on_pet_poke(wa)
                }
            }
            3 => {
                c.note_companion_click_up(Instant::now());
            }
            4 if !c.swipe_out_active => {
                c.note_companion_right_click_up(Instant::now());
                c.hub_open = !c.hub_open;
                if c.hub_open {
                    r.reset();
                    c.hovered_radial = false;
                    c.radial_bridge = false;
                    LayeredSurface::hide(2);
                    c.dismiss_transient_bubbles_for_hub();
                    c.hub_scroll = 0.;
                }
            }
            5 if c.hub_open => c.hub_scroll = (c.hub_scroll - delta).clamp(0., c.hub_max_scroll),
            6 if delta != 0.0 => self.change(|s| {
                let next = (s.scale + delta.signum() as f64 * 0.1).clamp(0.5, 2.5);
                s.scale = (next * 100.).round() / 100.;
            }),
            7 | 8 => c.set_file_drag_over(kind == 7),
            9 if c.hub_open => c.hub_open = false,
            _ => {}
        }
        self.pet.needs_redraw = true;
    }
    fn frame(&mut self) {
        if crate::screenshot_ui::is_open() {
            return;
        }
        self.drain();
        let p = win_monitor::get_cursor_pos();
        let wa = self.area();
        let hit = self.hit(p);
        let c = &mut self.pet;
        let r = &mut self.radial;
        let now = Instant::now();
        let dt = (now - self.last).as_secs_f32().clamp(0.0005, 0.05);
        self.last = now;
        let pulse = self.heartbeat.elapsed() >= Duration::from_secs(1);
        if pulse {
            self.heartbeat = now;
            screenshot::retry_missing((), &self.shared.lock().unwrap_or_else(|e| e.into_inner()));
            extern "C" {
                fn pal_fullscreen() -> bool;
            }
            c.fullscreen = unsafe { pal_fullscreen() };
            c.hidden_for_fs = c.settings.hide_in_fullscreen && c.fullscreen;
        }
        c.remote_hidden = !c.swipe_out_active
            && match c.settings.remote_display_mode.as_str() {
                "phone_only" => true,
                "both" => false,
                _ => self.remote.is_connected(),
            };
        let over = matches!(hit, Some(HitAction::PetBody));
        let ui = matches!(
            hit,
            Some(
                HitAction::MiniPlayerArea
                    | HitAction::MiniPlayerNext
                    | HitAction::MiniPlayerPrev
                    | HitAction::MiniPlayerPlayPause
            )
        );
        c.cursor_local = hit
            .as_ref()
            .map(|_| ((p.0 - c.main_surface_x()) as f32, (p.1 - c.win_y) as f32));
        c.set_bubble_hovered(matches!(
            hit,
            Some(
                HitAction::BubbleArea(_)
                    | HitAction::BubbleClose(_)
                    | HitAction::BubbleAction(..)
                    | HitAction::BubbleBodyClick(_)
                    | HitAction::BubbleCopy(_)
            )
        ));
        r.hovered_action = r
            .hit_test((p.0 - r.win_x) as f32, (p.1 - r.win_y) as f32)
            .filter(|_| r.progress > 0.1);
        c.hovered_radial = r.hovered_action.is_some();
        c.update_radial_bridge(r, p);
        if !over {
            c.radial_suppressed = false
        }
        if (over || ui) && (over != c.hovered_pet || ui != c.hovered_ui) {
            c.needs_redraw = true;
            c.hud_needs_redraw = true;
        }
        if over || ui || c.hovered_radial {
            c.set_hovered_pet(over);
            c.hovered_ui = ui;
            c.hover_leave_at = None
        } else if c.hovered_pet || c.hovered_ui {
            if c.is_radial_active() || c.hovered_ui {
                if now
                    >= *c
                        .hover_leave_at
                        .get_or_insert(now + Duration::from_millis(280))
                {
                    c.set_hovered_pet(false);
                    c.hovered_ui = false;
                    c.hover_leave_at = None;
                    c.needs_redraw = true
                }
            } else {
                c.set_hovered_pet(false);
                c.hovered_ui = false;
                c.hover_leave_at = None;
            }
        }
        if self.finder.tick(
            &self.ctx,
            &c.settings.finder,
            c.compiled_skin.skin.accent.as_deref().unwrap_or("#50a8eb"),
            p,
            c.dragging || c.file_drag_over || c.fullscreen || c.activity.activity == "gaming",
        ) {
            c.found_cursor(p);
        }
        let invite = c.settings.memory.consent.is_none();
        let moved = c.tick(wa, p, win_monitor::get_idle_ms());
        c.remote_hidden = !c.swipe_out_active
            && match c.settings.remote_display_mode.as_str() {
                "phone_only" => true,
                "both" => false,
                _ => self.remote.is_connected(),
            };
        if invite && c.settings.memory.consent == Some(false) {
            self.shared.lock().unwrap_or_else(|e| e.into_inner()).memory.consent = Some(false);
            settings_ui::invitation_shown();
            let _ = storage::save_settings_file(&c.settings);
        }
        {
            let mut s = self.shared.lock().unwrap_or_else(|e| e.into_inner());
            s.pos_x = c.settings.pos_x;
            s.pos_y = c.settings.pos_y;
        }
        let hidden = c.is_desktop_hidden();
        let (cx, cy, ..) = c.pet_screen_bounds();
        let scale = scale_at(cx, cy);
        let scale_changed = self.main.sync_scale(&self.ctx, scale)
            | self.hud.sync_scale(&self.ctx, scale)
            | self.menu.sync_scale(&self.ctx, scale);
        let redraw = moved || c.needs_redraw || self.hidden != hidden || pulse || scale_changed;
        self.hidden = hidden;
        if hidden {
            c.dragging = false;
            c.drag_moved = false;
            c.hub_resizing = None;
            c.clear_companion_click_down();
            c.needs_redraw = false;
            for id in 0..3 {
                LayeredSurface::hide(id)
            }
            if (c.settings.remote_display_enabled || c.settings.ios_pwa_enabled)
                && self.remote.is_connected()
                && redraw
            {
                c.render_skin_stage();
            }
        } else {
            c.last_wa = wa;
            if redraw
                && self
                    .main
                    .resize_scaled(&self.ctx, c.win_w, c.main_surface_height(), scale)
                    .is_ok()
            {
                c.render_main(&self.ctx, &mut self.main);
            }
            let interactive = hit.is_some() || c.dragging || c.hub_resizing.is_some();
            if redraw || interactive != self.interactive {
                self.interactive = interactive;
                self.main
                    .present(0, c.main_surface_x(), c.win_y, c.settings.opacity as f32, interactive);
            }
            if interactive || c.hovered_radial {
                let cursor_kind = if c.hovered_radial {
                    1
                } else {
                    match hit {
                        Some(HitAction::HubResize(HubResizeDir::N)) => 3,
                        Some(HitAction::HubResize(
                            HubResizeDir::W | HubResizeDir::E | HubResizeDir::NW | HubResizeDir::NE | HubResizeDir::SW | HubResizeDir::SE,
                        )) => 4,
                        Some(
                            HitAction::BubbleClose(_)
                            | HitAction::BubbleCopy(_)
                            | HitAction::BubbleBodyClick(_)
                            | HitAction::BubbleAction(_, _)
                            | HitAction::HubTab(_)
                            | HitAction::HubClear
                            | HitAction::HubSettings
                            | HitAction::HubClose
                            | HitAction::HubNotifClick(_)
                            | HitAction::HubNotifCopy(_)
                            | HitAction::HubNotifDismiss(_)
                            | HitAction::HubClipClick(_)
                            | HitAction::MiniPlayerPrev
                            | HitAction::MiniPlayerPlayPause
                            | HitAction::MiniPlayerNext,
                        ) => 1,
                        _ => 0,
                    }
                };
                if cursor_kind != self.last_cursor {
                    self.last_cursor = cursor_kind;
                    set_cursor(cursor_kind);
                }
            } else if self.last_cursor != 0 {
                self.last_cursor = 0;
            }
            if c.should_show_hud() {
                if redraw || c.hud_needs_redraw {
                    if let Ok((w, h)) = c.render_hud(&self.ctx, &mut self.hud, false) {
                        let (x, y, below) = c.compute_hud_pos(w, h, wa);
                        if below {
                            let _ = c.render_hud(&self.ctx, &mut self.hud, true);
                        }
                        self.hud.present(1, x, y, 1., false);
                        c.hud_needs_redraw = false;
                    }
                }
            } else {
                LayeredSurface::hide(1)
            }
            r.step(c.is_radial_active(), dt);
            if r.progress > 0.001
                && !c.hub_open
                && !settings_ui::popup_open()
                && r.render(
                    &self.ctx,
                    &mut self.menu,
                    c.pet_screen_bounds(),
                    wa,
                    1.,
                    c.lang(),
                    c.settings.sys_monitor_enabled,
                    c.settings.dock_to_taskbar,
                    c.away_started_at.is_some(),
                    c.overlay_occupies_top(),
                    c.overlay_occupies_bottom(),
                    c.overlay_bottom_screen_y(),
                )
                .is_ok()
            {
                self.menu.present(
                    2,
                    r.win_x,
                    r.win_y,
                    1.,
                    c.hovered_radial || r.pressed_action.is_some(),
                )
            } else {
                LayeredSurface::hide(2)
            }
        }
        if self.remote_active() && redraw {
            if pulse {
                self.pet.refresh_system_volume();
            }
            self.remote.push_frame(
                &self.pet.skin_stage.pixels,
                skin_engine::STAGE_W as u16,
                skin_engine::STAGE_H as u16,
                self.pet.sleeping || self.pet.settings.dnd,
            );
            self.remote
                .push_state_json(self.pet.build_remote_state_json(), false);
            if pulse {
                self.push_remote_hub_if_changed(false);
            }
        }
    }
}
#[no_mangle]
extern "C" fn rust_start() -> bool {
    match Desktop::new() {
        Ok(app) => {
            APP.with_borrow_mut(|s| *s = Some(app));
            true
        }
        Err(e) => {
            eprintln!("{e}");
            false
        }
    }
}
#[no_mangle]
extern "C" fn rust_event(kind: i32, id: i32, delta: f32) {
    use crate::clip_slots;
    if kind == 10 && (1001..=clip_slots::LAST).contains(&id) {
        crate::activity::shortcut_input();
    }
    if kind == 10 && (clip_slots::MENU..=clip_slots::LAST).contains(&id) {
        if settings_ui::capture_registered_shortcut(id) { return; }
        let info = APP.with(|cell| {
            let guard = cell.try_borrow().ok()?;
            let pet = &guard.as_ref()?.pet;
            Some((pet.lang(), pet.settings.clip_slots.clone()))
        });
        if let Some((lang, keys)) = info {
            if let Some(msg) = clip_slots::run(id, lang, &keys, ()) {
                APP.with(|cell| {
                    if let Ok(mut guard) = cell.try_borrow_mut() {
                        if let Some(app) = guard.as_mut() { app.pet.slot_notice(msg); }
                    }
                });
            }
        }
        return;
    }
    APP.with(|cell| {
        let Ok(mut guard) = cell.try_borrow_mut() else {
            return;
        };
        let Some(app) = guard.as_mut() else { return };
        match kind {
            0 => app.frame(),
            10 => app.command(id),
            11 => {
                app.pet.daily_stats.save();
                app.pet.save_position();
            }
            _ => app.mouse(kind, delta),
        }
    });
}
#[no_mangle]
extern "C" fn rust_files(paths: *const *const c_char, n: usize) {
    let files = unsafe { std::slice::from_raw_parts(paths, n) }
        .iter()
        .map(|p| std::path::PathBuf::from(unsafe { CStr::from_ptr(*p) }.to_string_lossy().as_ref()))
        .collect();
    APP.with_borrow(|slot| {
        if let Some(app) = slot {
            app.pet.bus.send(AppEvent::FilesDropped(files))
        }
    });
}

#[no_mangle]
extern "C" fn rust_menu() {
    APP.with(|cell| {
        if let Ok(guard) = cell.try_borrow() {
            if let Some(app) = guard.as_ref() {
                update_menu(app);
            }
        }
    });
}
fn update_menu(app: &Desktop) {
    extern "C" {
        fn pal_menu(id: i32, p: *const u8, n: usize, state: i32);
    }
    let lang = app.pet.lang();
    let tr = crate::i18n::tr;
    let sys_mon = app.pet.settings.sys_monitor_enabled;
    let dnd = app.pet.settings.dnd;
    let away = app.pet.away_started_at.is_some();
    let remote = app.remote.is_connected();
    let hidden = app.pet.user_hidden;
    let remote_lbl = if remote {
        tr(lang, "Внешний экран (подключён)", "External Display (connected)")
    } else {
        tr(lang, "Внешний экран…", "External Display…")
    };
    let show_lbl = if hidden {
        tr(lang, "Показать", "Show")
    } else {
        tr(lang, "Показать / Скрыть", "Show / Hide")
    };
    let items: [(i32, &str, bool); 13] = [
        (0, "", false),
        (12, tr(lang, "Напомнить…", "Remind me…"), false),
        (2, tr(lang, "Настройки…", "Settings…"), false),
        (5, tr(lang, "Сделать скриншот", "Take screenshot"), false),
        (3, tr(lang, "Мониторинг ПК", "PC Monitor"), sys_mon),
        (4, tr(lang, "Режим «Не беспокоить»", "Do Not Disturb"), dnd),
        (10, tr(lang, "Перерыв", "Break"), away),
        (7, tr(lang, "Сбросить таймер перерыва", "Reset break timer"), false),
        (8, tr(lang, "Вернуть питомца", "Reset position"), false),
        (11, remote_lbl, remote),
        (1, show_lbl, false),
        (-1, "", false),
        (9, tr(lang, "Выход", "Quit"), false),
    ];
    for (id, label, checked) in items {
        unsafe { pal_menu(id, label.as_ptr(), label.len(), checked as i32) }
    }
}

#[no_mangle]
extern "C" fn rust_interval() -> u32 {
    APP.with(|cell| {
        cell.try_borrow()
            .ok()
            .and_then(|state| {
                state.as_ref().map(|app| {
                    app.pet
                        .frame_interval(app.finder.fast(), &app.radial)
                })
            })
            .unwrap_or(55)
    })
}
