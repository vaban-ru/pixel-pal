use super::*;
use crate::{
    i18n::tr,
    memory::STORE,
    reminders::{self, QUEUE},
};
use chrono::Local;
#[derive(Default)]
pub(super) struct Panel {
    last_refresh: i64,
    pub focus: bool,
    pub(super) input: String,
    pub(super) preset: Option<i64>,
    pub(super) selected_delay: Option<i64>,
    editing: Option<u64>,
    confirm: bool,
    pub(super) error: bool,
}
pub(super) fn chip(ui: &mut egui::Ui, p: Palette, text: &str, selected: bool) -> egui::Response {
    let font = egui::FontId::proportional(14.);
    let width = (ui
        .painter()
        .layout_no_wrap(text.into(), font.clone(), p.ink)
        .size()
        .x
        + 28.)
        .max(36.);
    let (rect, response) = ui.allocate_exact_size(Vec2::new(width, 34.), Sense::click());
    let bg = if selected {
        p.accent_soft
    } else if response.hovered() {
        p.field_bg_hover
    } else {
        p.field_bg
    };
    ui.painter().rect_filled(rect, CornerRadius::same(10), bg);
    if selected || response.hovered() {
        ui.painter().rect_stroke(
            rect,
            CornerRadius::same(10),
            Stroke::new(1.0_f32, p.accent),
            egui::StrokeKind::Inside,
        );
    }
    ui.painter().text(
        rect.center(),
        egui::Align2::CENTER_CENTER,
        text,
        font,
        if selected { p.accent } else { p.ink },
    );
    response.on_hover_cursor(egui::CursorIcon::PointingHand)
}
pub(super) fn controls(ui: &mut egui::Ui, body: impl FnOnce(&mut egui::Ui)) {
    ui.add_space(6.);
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = Vec2::new(8., 8.);
        ui.set_min_height(34.);
        body(ui);
    });
    ui.add_space(6.);
}
pub(super) const DELAYS: [i64; 5] = [5, 15, 30, 60, 120];

pub(super) fn delay_label(min: i64, l: Lang) -> String {
    if min < 60 {
        format!("{min} {}", tr(l, "мин", "min"))
    } else {
        format!("{} {}", min / 60, tr(l, "ч", "h"))
    }
}

fn strip_leading_datetime_prefix(input: &str) -> Option<&str> {
    let trimmed = input.trim_start();
    let bytes = trimmed.as_bytes();
    // Match "DD.MM.YYYY HH:MM" followed by whitespace (e.g. from Edit on a missed reminder where ts <= now).
    if bytes.len() < 16 {
        return None;
    }
    let is_d = |idx: usize| bytes[idx].is_ascii_digit();
    if is_d(0)
        && is_d(1)
        && bytes[2] == b'.'
        && is_d(3)
        && is_d(4)
        && bytes[5] == b'.'
        && is_d(6)
        && is_d(7)
        && is_d(8)
        && is_d(9)
        && bytes[10].is_ascii_whitespace()
        && is_d(11)
        && is_d(12)
        && bytes[13] == b':'
        && is_d(14)
        && is_d(15)
    {
        let rest = &trimmed[16..];
        if rest.is_empty() || rest.as_bytes()[0].is_ascii_whitespace() {
            return Some(rest.trim_start());
        }
    }
    None
}

impl Panel {
    pub(super) fn set_delay(&mut self, min: i64, now: chrono::DateTime<Local>) {
        if let Some((_, body)) = reminders::parse(&self.input, now) {
            self.input = body;
        } else if let Some(body) = strip_leading_datetime_prefix(&self.input) {
            self.input = body.to_owned();
        }
        self.selected_delay = Some(min);
        self.preset = Some(now.timestamp() + 60 * min);
    }

    pub(super) fn parsed(&self, now: chrono::DateTime<Local>) -> Option<(i64, String)> {
        self.preset.map(|ts| (ts, self.input.trim().to_owned()))
            .or_else(|| reminders::parse(&self.input, now))
    }

    pub(super) fn refresh(&mut self) -> bool {
        let sec = Local::now().timestamp();
        let changed = sec != self.last_refresh;
        self.last_refresh = sec;
        changed
    }
}
impl SettingsWindow {
    pub(super) fn personal_memory(&mut self, ui: &mut egui::Ui, p: Palette, l: Lang) {
        let summary = STORE.with_borrow(|m| m.summary(l));
        tg_page_header(
            ui,
            p,
            tr(l, "Что я о тебе знаю", "What I know about you"),
            &summary,
        );
        let mut changed = false;
        let o = &mut self.settings.memory;
        tg_card(ui,p,tr(l,"Личная память","Personal memory"),tr(l,"Сводки и памятные даты хранятся на этом ПК, пока ты их не удалишь. Без текстов окон и переписки.","Summaries and milestones stay on this PC until you delete them. No window titles or messages."),|_|{},|ui|{
 let mut enabled=o.consent==Some(true);
 self.search.anchor(ui, K::Habits);
 if tg_switch_row(ui,p,tr(l,"Запоминать привычки","Learn my habits"),tr(l,"До включения данные не собираются","No collection until enabled"),&mut enabled,false){o.consent=Some(enabled);changed=true}

 self.search.anchor(ui, K::Routine);
 changed|=tg_switch_row(ui,p,tr(l,"Распорядок и занятия","Routine and activities"),tr(l,"Время активности, перерывы, рекорды","Active hours, breaks and records"),&mut o.routine,true);
 self.search.anchor(ui, K::Apps);
 changed|=tg_switch_row(ui,p,tr(l,"Приложения","Applications"),tr(l,"Название процесса и время использования","Process name and usage time"),&mut o.apps,true);
 self.search.anchor(ui, K::Tracks);
 changed|=tg_switch_row(ui,p,tr(l,"Музыка","Music"),tr(l,"Композиции и исполнители","Songs and artists"),&mut o.music,true);
 ui.add_space(8.);
 self.search.anchor(ui, K::Exclude);
 ui.label(tr(l,"Исключить программы через запятую","Exclude apps, separated by commas"));
 ui.add_space(6.);changed|=tg_text_input(ui,p,"excluded",&mut o.excluded,ui.available_width(),"chrome, Telegram",egui::FontId::proportional(14.),Align::LEFT,None,false).changed();
 ui.add_space(10.);
 self.search.anchor(ui, K::Remarks);
 ui.label(tr(l,"Личные реплики в день","Personal remarks per day"));
 controls(ui,|ui|{
 for (i,s) in [tr(l,"Выкл.","Off"),tr(l,"Редко · 1","Rare · 1"),tr(l,"Обычно · 2","Normal · 2"),tr(l,"Часто · 3","Often · 3")].iter().enumerate(){if chip(ui,p,s,o.frequency==i as u8).clicked(){o.frequency=i as u8;changed=true}}
 });
 });
        let today = crate::memory::active_date(Local::now());
        let (facts, status) = STORE.with_borrow(|m| {
            let facts = m.facts(o, l, today);
            let status = m.status(o, l, today, &facts);
            (facts, status)
        });
        tg_card(
            ui,
            p,
            tr(l, "Наблюдения и даты", "Observations and milestones"),
            tr(
                l,
                "Под каждым фактом указано его основание. × удаляет наблюдение.",
                "Each fact includes its evidence. × forgets it.",
            ),
            |_| {},
            |ui| {
                ui.weak(&status.collected_line);
                if !status.pending_hints.is_empty() {
                    ui.add_space(4.);
                    ui.weak(format!(
                        "{}: {}",
                        tr(l, "Ещё накапливаю", "Still gathering"),
                        status.pending_hints.join(" · ")
                    ));
                }
                if facts.is_empty() {
                    ui.add_space(6.);
                    ui.label(tr(
                        l,
                        "Пока присматриваюсь к твоим привычкам — факты появятся автоматически.",
                        "Still learning your routines — observations will appear automatically.",
                    ));
                }
                let mut last = "";
                for fact in facts {
                    let group = match fact.key.split(':').next().unwrap_or_default() {
                        "app" => tr(l, "Любимые приложения", "Favorite apps"),
                        "track" | "artist" => tr(l, "Музыка", "Music"),
                        "event" => tr(l, "Наши даты", "Milestones"),
                        "work" | "session" | "cpm" => tr(l, "Рекорды", "Records"),
                        _ => tr(l, "Распорядок и привычки", "Routine and habits"),
                    };
                    if last != group {
                        ui.add_space(12.);
                        ui.colored_label(p.accent, group);
                        ui.add_space(6.);
                        last = group;
                    }
                    ui.push_id(&fact.key, |ui| {
                        ui.add_space(6.);
                        ui.horizontal(|ui| {
                            if chip(ui, p, "×", false)
                                .on_hover_text(tr(l, "Забыть", "Forget"))
                                .clicked()
                            {
                                STORE.with_borrow_mut(|m| m.forget(&fact.key))
                            }
                            ui.vertical(|ui| {
                                ui.strong(fact.label);
                                ui.add_space(3.);
                                ui.weak(fact.why);
                            });
                        });
                        ui.add_space(6.);
                        ui.separator();
                    });
                }
            },
        );
        if !summary.is_empty() {
            if self.personal.confirm {
                ui.label(tr(
                    l,
                    "Удалить все наблюдения, даты и счётчики?",
                    "Erase all observations, dates and totals?",
                ));
                ui.horizontal(|ui| {
                    if tg_capsule_btn(ui, p, tr(l, "Да, забыть", "Yes, erase"), BtnKind::Danger, true)
                        .clicked()
                    {
                        STORE.with_borrow_mut(|m| m.clear());
                        self.personal.confirm = false;
                        o.consent = Some(false);
                        changed = true
                    }
                    if chip(ui, p, tr(l, "Отмена", "Cancel"), false).clicked() {
                        self.personal.confirm = false
                    }
                });
            } else if tg_capsule_btn(
                ui,
                p,
                tr(l, "Забыть всё", "Forget everything"),
                BtnKind::DangerSoft,
                true,
            )
            .clicked()
            {
                self.personal.confirm = true
            }
        }
        if changed {
            self.commit_settings()
        }
    }
    fn personal_key(&mut self, ui: &mut egui::Ui, p: Palette, l: Lang, k: RecordingHotkey) {
        controls(ui, |ui| {
            ui.label(tr(l, "Горячая клавиша", "Shortcut"));
            let v = if k == RecordingHotkey::Finder {
                &self.settings.finder.hotkey
            } else {
                &self.settings.reminder_hotkey
            };
            let show_clear = !v.is_empty() || self.recording_hotkey == k;
            let label = if self.recording_hotkey == k {
                tr(l, "Нажмите клавиши…", "Press keys…").into()
            } else if v.is_empty() {
                tr(l, "Назначить", "Assign").into()
            } else {
                format_hotkey_display(v)
            };
            let recording = self.recording_hotkey == k;
            let kind = if recording {
                BtnKind::Primary
            } else {
                BtnKind::Secondary
            };
            if tg_capsule_btn(ui, p, &label, kind, true).clicked() {
                self.set_recording_hotkey(if recording { RecordingHotkey::None } else { k });
            }
            if show_clear
                && chip(ui, p, "×", false)
                    .on_hover_text(tr(l, "Убрать сочетание", "Clear shortcut"))
                    .clicked()
            {
                self.assign_shortcut(k, String::new());
            }
        });
        let recording = self.recording_hotkey == k;
        let unavailable = !crate::screenshot::registered(k.id())
            && if k == RecordingHotkey::Reminder {
                !self.settings.reminder_hotkey.is_empty()
            } else {
                !self.settings.finder.hotkey.is_empty()
            };
        if unavailable && !recording {
            ui.colored_label(
                p.danger,
                tr(
                    l,
                    "Сочетание занято. Выбери другое.",
                    "Shortcut unavailable. Choose another.",
                ),
            );
        }
        if recording {
            ui.label(if cfg!(target_os = "macos") {
                tr(l, "Нажми сочетание. Esc отменяет запись. Если macOS перехватывает клавиши, выбери вариант ниже.",
                    "Press a shortcut. Esc cancels. If macOS intercepts the keys, choose an option below.")
            } else {
                tr(l, "Нажми сочетание. Esc отменяет запись. Если Windows перехватывает клавиши, выбери вариант ниже.",
                    "Press a shortcut. Esc cancels. If Windows intercepts the keys, choose an option below.")
            });
        }
        if recording || unavailable {
            controls(ui, |ui| {
                let options = if k == RecordingHotkey::Reminder {
                    crate::screenshot::REMINDER_ALTERNATIVES
                } else {
                    ["Ctrl+Alt+Shift+F", "Ctrl+Shift+F8", "Ctrl+Alt+F8"]
                };
                for combo in options {
                    if chip(ui, p, &format_hotkey_display(combo), false).clicked() {
                        self.assign_shortcut(k, combo.into());
                    }
                }
            });
        } else {
            ui.weak(tr(
                l,
                "Нажми на сочетание, чтобы изменить его.",
                "Click the shortcut to change it.",
            ));
        }
    }
    pub(super) fn personal_finder(&mut self, ui: &mut egui::Ui, p: Palette, l: Lang) -> bool {
        let mut changed = false;
        tg_card(
            ui,
            p,
            tr(l, "Где мой курсор?", "Find my cursor"),
            tr(
                l,
                "Быстро потряси мышкой, чтобы подсветить указатель.",
                "Shake the mouse to highlight the pointer.",
            ),
            |_| {},
            |ui| {
                let o = &mut self.settings.finder;
                self.search.anchor(ui, K::Shake);
                changed |= tg_switch_row(
                    ui,
                    p,
                    tr(l, "Поиск встряхиванием", "Shake to find"),
                    "",
                    &mut o.enabled,
                    false,
                );
                self.search.anchor(ui, K::Flash);
                changed |= tg_switch_row(
                    ui,
                    p,
                    tr(l, "Фонарик у питомца", "Pet flashlight"),
                    "",
                    &mut o.reaction,
                    true,
                );
                self.search.anchor(ui, K::Speech);
                changed |= tg_switch_row(ui, p, tr(l, "Реплики", "Comments"), "", &mut o.speech, true);
                self.search.anchor(ui, K::Sensitivity);
                controls(ui, |ui| {
                    ui.label(tr(l, "Чувствительность", "Sensitivity"));
                    for (i, label) in [
                        tr(l, "Низкая", "Low"),
                        tr(l, "Средняя", "Medium"),
                        tr(l, "Высокая", "High"),
                    ]
                    .iter()
                    .enumerate()
                    {
                        if chip(ui, p, label, o.sensitivity == i as u8).clicked() {
                            o.sensitivity = i as u8;
                            changed = true
                        }
                    }
                });
                ui.add_space(8.);
                let mut seconds = o.seconds as f64;
                self.search.anchor(ui, K::Duration);
                if tg_slider_row_f64(
                    ui,
                    p,
                    tr(l, "Длительность", "Duration"),
                    &mut seconds,
                    0.6..=4.0,
                    0.1,
                    format!("{:.1} {}", o.seconds, tr(l, "с", "s")),
                ) {
                    o.seconds = seconds as f32;
                    changed = true
                }
                ui.add_space(8.);
                self.search.anchor(ui, K::Color);
                controls(ui, |ui| {
                    ui.label(tr(l, "Цвет", "Color"));
                    if chip(ui, p, tr(l, "Цвет скина", "Skin accent"), o.color.is_empty()).clicked()
                    {
                        o.color.clear();
                        changed = true
                    }
                    for (hex, col) in [
                        ("#50a8eb", [80, 168, 235]),
                        ("#ffbf42", [255, 191, 66]),
                        ("#ff587a", [255, 88, 122]),
                        ("#42f7a4", [66, 247, 164]),
                    ] {
                        let resp = ui.add_sized(
                            [34., 34.],
                            egui::Button::new("").fill(Color32::from_rgb(col[0], col[1], col[2])),
                        );
                        if o.color == hex {
                            let c = resp.rect.center();
                            let st = Stroke::new(2.0_f32, Color32::BLACK);
                            ui.painter().line_segment(
                                [Pos2::new(c.x - 5.0, c.y + 0.5), Pos2::new(c.x - 1.5, c.y + 4.0)],
                                st,
                            );
                            ui.painter().line_segment(
                                [Pos2::new(c.x - 1.5, c.y + 4.0), Pos2::new(c.x + 5.5, c.y - 3.5)],
                                st,
                            );
                        }
                        if resp.clicked() {
                            o.color = hex.into();
                            changed = true
                        }
                    }
                });
                self.search.anchor(ui, K::FinderKey);
                self.personal_key(ui, p, l, RecordingHotkey::Finder);
            },
        );
        changed
    }
    pub(super) fn close_quick(&self) {
        #[cfg(target_os = "macos")]
        unsafe { pal_panel_close(self.hwnd); }
        #[cfg(windows)]
        unsafe {
            let _ = windows::Win32::UI::WindowsAndMessaging::PostMessageW(
                self.hwnd,
                WM_CLOSE,
                WPARAM(0),
                LPARAM(0),
            );
        }
    }
    fn personal_editor(&mut self, ui: &mut egui::Ui, p: Palette, l: Lang) {
        let now = Local::now();
        ui.heading(tr(l, "О чём напомнить?", "Remind me about…"));
        ui.add_space(10.);
        let input = tg_text_input(
            ui,
            p,
            "alarm-text",
            &mut self.personal.input,
            ui.available_width(),
            tr(
                l,
                "Через 20 минут выключить духовку",
                "In 20 minutes turn off the oven",
            ),
            egui::FontId::proportional(15.),
            Align::LEFT,
            Some(240),
            false,
        );
        if std::mem::take(&mut self.personal.focus) {
            input.request_focus();
            input.scroll_to_me(Some(Align::Center))
        }
        let enter = input.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
        ui.add_space(8.);
        controls(ui, |ui| {
            for min in DELAYS {
                if chip(ui, p, &delay_label(min, l), self.personal.selected_delay == Some(min)).clicked() {
                    self.personal.set_delay(min, now);
                    input.request_focus()
                }
            }
        });
        ui.add_space(8.);
        let parsed = self.personal.parsed(now);
        if let Some((ts, _)) = &parsed {
            ui.horizontal(|ui| {
                ui.strong(reminders::display(*ts));
                if self.personal.preset.is_some()
                    && chip(ui, p, "×", false)
                        .on_hover_text(tr(l, "Сбросить время", "Reset time"))
                        .clicked()
                {
                    self.personal.preset = None;
                    self.personal.selected_delay = None;
                }
            });
        } else {
            ui.weak(tr(
                l,
                "Выбери срок или укажи дату и время, например 25.12.2027 12:00",
                "Choose a delay or enter a date and time, e.g. 25.12.2027 12:00",
            ));
        }
        ui.add_space(6.);
        let valid = parsed
            .as_ref()
            .is_some_and(|(ts, text)| *ts > now.timestamp() && !text.is_empty());
        controls(ui, |ui| {
            let label = if self.personal.editing.is_some() {
                tr(l, "Сохранить", "Save")
            } else {
                tr(l, "Создать", "Create")
            };
            if (tg_capsule_btn(ui, p, label, BtnKind::Primary, valid).clicked() || enter) && valid {
                let (ts, text) = parsed.unwrap();
                if reminders::update(|q| q.put(self.personal.editing, text, ts, now.timestamp())) {
                    self.personal = Default::default();
                    self.set_toast(tr(l, "Сохранено", "Saved"))
                } else {
                    self.personal.error = true
                }
            }
            if self.personal.editing.is_some()
                && chip(ui, p, tr(l, "Отмена", "Cancel"), false).clicked()
            {
                self.personal = Default::default()
            }
        });
        if self.personal.error {
            ui.colored_label(p.danger, tr(l, "Ошибка сохранения", "Could not save"));
        }
    }
    pub(super) fn personal_reminders(&mut self, ui: &mut egui::Ui, p: Palette, l: Lang) {
        tg_page_header(
            ui,
            p,
            tr(l, "Напоминания", "Reminders"),
            tr(
                l,
                "Разовые события по местному времени. После сна я покажу пропущенные.",
                "One-time reminders in local time. I'll catch up after sleep.",
            ),
        );
        if self.personal.editing.is_some() {
            tg_card(
                ui,
                p,
                tr(l, "Изменить напоминание", "Edit reminder"),
                "",
                |_| {},
                |ui| {
                    self.personal_editor(ui, p, l);
                    self.search.anchor(ui, K::ReminderKey);
                    self.personal_key(ui, p, l, RecordingHotkey::Reminder);
                },
            );
        } else {
            tg_card(
                ui,
                p,
                tr(l, "Быстрый ввод", "Quick entry"),
                tr(
                    l,
                    "Будильник в меню питомца открывает окно ввода рядом с ним.",
                    "The alarm in the pet menu opens a small window next to your pal.",
                ),
                |_| {},
                |ui| {
                    if tg_capsule_btn(
                        ui,
                        p,
                        tr(l, "Новое напоминание", "New reminder"),
                        BtnKind::Primary,
                        true,
                    )
                    .clicked()
                    {
                        self.bus.send(AppEvent::OpenSettings(Some("quick".into())))
                    }
                    ui.add_space(10.);
                    self.search.anchor(ui, K::ReminderKey);
                    self.personal_key(ui, p, l, RecordingHotkey::Reminder);
                },
            );
        }
        let now = Local::now().timestamp();
        let mut items = QUEUE.with_borrow(|q| q.items.clone());
        items.sort_by_key(|r| r.due);
        for (past, title) in [
            (true, tr(l, "Пропущенные", "Missed")),
            (false, tr(l, "Предстоящие", "Upcoming")),
        ] {
            tg_card(
                ui,
                p,
                title,
                "",
                |_| {},
                |ui| {
                    let mut empty = true;
                    for r in items.iter().filter(|r| (r.due <= now) == past) {
                        empty = false;
                        ui.push_id(r.id, |ui| {
                            ui.add_space(8.);
                            ui.weak(reminders::display(r.due));
                            ui.add_space(4.);
                            ui.strong(&r.text);
                            ui.add_space(4.);
                            controls(ui, |ui| {
                                if chip(ui, p, tr(l, "Изменить", "Edit"), false).clicked() {
                                    self.personal.input = format!("{} {}", reminders::display(r.due), r.text);
                                    self.personal.editing = Some(r.id);
                                    self.personal.preset = None;
                                    self.personal.selected_delay = None;
                                    self.personal.focus = true;
                                }
                                for (m, label) in [
                                    (5, tr(l, "+5 мин", "+5 min")),
                                    (15, tr(l, "+15 мин", "+15 min")),
                                    (
                                        0,
                                        if past {
                                            tr(l, "Готово", "Done")
                                        } else {
                                            tr(l, "Удалить", "Delete")
                                        },
                                    ),
                                ] {
                                    if chip(ui, p, label, false).clicked() {
                                        if !reminders::update(|q| {
                                            q.change(r.id, m, if past { now } else { r.due })
                                        }) {
                                            self.personal.error = true
                                        } else if self.personal.editing == Some(r.id) {
                                            self.personal = Default::default()
                                        }
                                    }
                                }
                            });
                            ui.separator();
                        });
                    }
                    if empty {
                        ui.weak(tr(l, "Здесь пока пусто", "Nothing here yet"));
                    }
                },
            );
        }
    }
}
