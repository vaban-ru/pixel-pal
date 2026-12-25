use super::*;

struct Page {
    tab: SettingsTab,
    icon: NavIcon,
    key: K,
    targets: &'static [K],
}

const GROUPS: &[(K, &[Page])] = &[
    (
        K::Pet,
        &[
            Page {
                tab: SettingsTab::Skins,
                icon: NavIcon::Skins,
                key: K::Skins,
                targets: &[K::Achievements, K::Wardrobe, K::Studio],
            },
            Page {
                tab: SettingsTab::System,
                icon: NavIcon::System,
                key: K::System,
                targets: &[K::Size, K::Opacity, K::HoverDelay, K::Eyes, K::Motion, K::Dock, K::Hide, K::Center],
            },
            Page {
                tab: SettingsTab::Memory,
                icon: NavIcon::Memory,
                key: K::Memory,
                targets: &[
                    K::Habits,
                    K::Routine,
                    K::Apps,
                    K::Tracks,
                    K::Exclude,
                    K::Remarks,
                ],
            },
        ],
    ),
    (
        K::Work,
        &[
            Page {
                tab: SettingsTab::Breaks,
                icon: NavIcon::Breaks,
                key: K::Breaks,
                targets: &[
                    K::Interval,
                    K::Idle,
                    K::Delay,
                    K::Rest,
                    K::Escalate,
                    K::Test,
                    K::SmokeTimer,
                ],
            },
            Page {
                tab: SettingsTab::Reminders,
                icon: NavIcon::Reminders,
                key: K::Reminders,
                targets: &[K::ReminderKey],
            },
            Page {
                tab: SettingsTab::Stats,
                icon: NavIcon::Stats,
                key: K::Stats,
                targets: &[K::Summary, K::SummaryTime, K::History],
            },
        ],
    ),
    (
        K::Tools,
        &[
            Page {
                tab: SettingsTab::Smart,
                icon: NavIcon::Smart,
                key: K::Smart,
                targets: &[
                    K::Player,
                    K::Beat,
                    K::Files,
                    K::Trash,
                    K::Watcher,
                    K::Clipboard,
                    K::Slots,
                ],
            },
            Page {
                tab: SettingsTab::Screenshots,
                icon: NavIcon::Screenshots,
                key: K::Screenshots,
                targets: &[K::PrtSc, K::Region, K::Full, K::Editor],
            },
            Page {
                tab: SettingsTab::Finder,
                icon: NavIcon::Finder,
                key: K::Finder,
                targets: &[
                    K::Shake,
                    K::Flash,
                    K::Speech,
                    K::Sensitivity,
                    K::Duration,
                    K::Color,
                    K::FinderKey,
                ],
            },
            Page {
                tab: SettingsTab::Monitor,
                icon: NavIcon::Monitor,
                key: K::Monitor,
                targets: &[
                    K::Hud,
                    K::Refresh,
                    K::Cpu,
                    K::Gpu,
                    K::Disk,
                    K::Battery,
                    K::Uptime,
                    K::Drive,
                ],
            },
        ],
    ),
    (
        K::App,
        &[
            Page {
                tab: SettingsTab::General,
                icon: NavIcon::General,
                key: K::General,
                targets: &[K::Dnd, K::Startup, K::Sound, K::Theme, K::Language],
            },
            Page {
                tab: SettingsTab::Notifications,
                icon: NavIcon::Notifications,
                key: K::Notifications,
                targets: &[
                    K::Notify,
                    K::Banner,
                    K::MuteSysNotif,
                    K::CustomSound,
                    K::Bubble,
                    K::Grouping,
                    K::Font,
                    K::Ignore,
                ],
            },
            Page {
                tab: SettingsTab::Remote,
                icon: NavIcon::Remote,
                key: K::Remote,
                targets: &[K::Pair, K::IosPwa, K::Mode, K::Audio],
            },
            Page {
                tab: SettingsTab::Updates,
                icon: NavIcon::Updates,
                key: K::Updates,
                targets: &[K::AutoCheck],
            },
        ],
    ),
];

#[derive(Default)]
pub(super) struct Search {
    pub query: String,
    target: Option<K>,
    highlight: Option<(K, Instant)>,
    reveal: bool,
    pub repaint: bool,
    pub reset_scroll: bool,
}

impl Search {
    pub(super) fn new() -> Self {
        Self {
            reveal: true,
            ..Default::default()
        }
    }

    pub(super) fn expire(&mut self) -> bool {
        if self
            .highlight
            .is_some_and(|(_, until)| Instant::now() >= until)
        {
            self.highlight = None;
            return true;
        }
        false
    }

    pub(super) fn anchor(&mut self, ui: &mut egui::Ui, key: K) {
        if self.target == Some(key) {
            if key != K::Dnd {
                ui.scroll_to_cursor(Some(Align::Center));
            }
            self.highlight = Some((key, Instant::now() + std::time::Duration::from_secs(3)));
            self.target = None;
            self.repaint = true;
        }
        if self.highlight.is_some_and(|(active, _)| active == key) {
            let at = ui.next_widget_position() + Vec2::new(-9., 3.);
            let accent = ui.visuals().selection.bg_fill;
            ui.painter()
                .rect_filled(Rect::from_min_size(at, Vec2::new(4., 25.)), 2., accent);
        }
    }
}

fn normalize(text: &str) -> String {
    text.to_lowercase()
        .replace('ё', "е")
        .replace(['-', '‑'], " ")
}

const fn is_windows_only_target(key: K) -> bool {
    matches!(key, K::PrtSc | K::Banner | K::MuteSysNotif)
}

fn results(query: &str) -> Vec<(SettingsTab, K)> {
    let query = normalize(query.trim());
    if query.trim().is_empty() {
        return Vec::new();
    }
    let mut hits = Vec::new();
    for (_, pages) in GROUPS {
        for page in *pages {
            let section = normalize(page.key.terms());
            for &key in std::iter::once(&page.key).chain(page.targets) {
                if !cfg!(windows) && is_windows_only_target(key) {
                    continue;
                }
                let terms = normalize(key.terms());
                let matches = query
                    .split_whitespace()
                    .all(|word| terms.contains(word) || section.contains(word));
                if matches && query.split_whitespace().any(|word| terms.contains(word)) {
                    let tab = match key {
                        K::Studio => SettingsTab::Studio,
                        K::Achievements => SettingsTab::Achievements,
                        K::Wardrobe => SettingsTab::Wardrobe,
                        _ => page.tab,
                    };
                    hits.push((tab, key));
                }
            }
        }
    }
    hits.sort_by_cached_key(|(_, key)| {
        let direct = [Lang::Ru, Lang::En].map(|l| normalize(key.text(l)));
        if direct.iter().any(|t| t == &query) {
            0
        } else if direct.iter().any(|t| t.starts_with(&query)) {
            1
        } else if GROUPS
            .iter()
            .flat_map(|(_, pages)| *pages)
            .any(|p| p.key == *key)
            && direct.iter().any(|t| t.contains(&query))
        {
            2
        } else {
            3
        }
    });
    hits
}

impl SettingsWindow {
    pub(super) fn navigate(&mut self, tab: SettingsTab, target: Option<K>) {
        let prev = self.tab;
        self.tab = tab;
        if prev != tab
            && matches!(prev, SettingsTab::Studio | SettingsTab::Wardrobe)
        {
            self.studio_tex = None;
            self.wardrobe_tex = None;
        }
        self.search = Search {
            target,
            reset_scroll: true,
            reveal: true,
            repaint: true,
            ..Default::default()
        };
        self.set_recording_hotkey(RecordingHotkey::None);
        if tab == SettingsTab::Stats {
            self.daily_stats = DailyStatsStore::load().data;
        }
        self.sync_preview_flag();
    }

    pub(super) fn navigation(&mut self, ui: &mut egui::Ui, pal: Palette, lang: Lang) {
        // Use the same columns for the magnifier, menu icons and labels.
        const ICON_X: f32 = 18.;
        const LABEL_X: f32 = 34.;
        let id = ui.make_persistent_id("settings_search");
        let focused = ui.memory(|m| m.has_focus(id));
        let font = egui::FontId::proportional(14.);
        let pad = ((36. - ui.fonts_mut(|f| f.row_height(&font))) / 2.).round() as i8;
        let frame = egui::Frame::NONE
            .fill(if focused {
                pal.surface_sunken
            } else {
                pal.field_bg
            })
            .stroke(Stroke::new(
                1.0_f32,
                if focused { pal.accent } else { pal.border },
            ))
            .corner_radius(10.)
            .inner_margin(Margin {
                left: LABEL_X as i8 - 1,
                right: 32,
                top: pad - 1,
                bottom: pad + 1,
            });
        let field = ui.add(
            egui::TextEdit::singleline(&mut self.search.query)
                .id(id)
                .frame(frame)
                .font(font)
                .desired_width(ui.available_width())
                .vertical_align(Align::Center)
                .hint_text(RichText::new(K::Search.text(lang)).size(14.)),
        );
        let edited = field.changed();
        self.search.repaint |= edited || field.gained_focus() || field.lost_focus();
        if ui.input_mut(|i| {
            i.consume_key(Modifiers::CTRL, Key::F)
                || (cfg!(target_os = "macos") && i.consume_key(Modifiers::COMMAND, Key::F))
        }) {
            field.request_focus();
            self.search.repaint = true;
        }
        if field.has_focus() && self.recording_hotkey != RecordingHotkey::None {
            self.set_recording_hotkey(RecordingHotkey::None);
        }
        let submit = field.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));

        let lens = field.rect.left_center() + Vec2::new(ICON_X - 1., -1.);
        let stroke = Stroke::new(1.6_f32, if focused { pal.accent } else { pal.ink_muted });
        ui.painter().circle_stroke(lens, 5., stroke);
        ui.painter()
            .line_segment([lens + Vec2::splat(3.6), lens + Vec2::splat(7.)], stroke);
        if !self.search.query.is_empty() {
            let center = field.rect.right_center() - Vec2::new(18., 0.);
            let clear = ui
                .interact(
                    Rect::from_center_size(center, Vec2::splat(28.)),
                    id.with("clear"),
                    Sense::click(),
                )
                .on_hover_cursor(egui::CursorIcon::PointingHand)
                .on_hover_text(K::Clear.text(lang));
            if clear.hovered() {
                ui.painter().circle_filled(center, 11., pal.surface_hover);
            }
            for y in [-4., 4.] {
                let d = Vec2::new(4., y);
                ui.painter().line_segment(
                    [center - d, center + d],
                    Stroke::new(1.6_f32, pal.ink_secondary),
                );
            }
            if clear.clicked() || ui.input(|i| i.key_pressed(Key::Escape)) {
                self.search.query.clear();
                self.search.repaint = true;
                self.search.reveal = true;
                if clear.clicked() {
                    field.request_focus();
                }
            }
        }
        ui.add_space(6.);
        let available = (ui.available_height() - 68.).max(60.);
        let query = self.search.query.trim();
        if !query.is_empty() {
            let hits = results(query);
            let mut selected = None;
            let mut area = egui::ScrollArea::vertical()
                .id_salt("results")
                .max_height(available);
            if edited {
                area = area.vertical_scroll_offset(0.);
            }
            area.show(ui, |ui| {
                if hits.is_empty() {
                    ui.weak(K::Empty.text(lang));
                }
                for (i, &(tab, key)) in hits.iter().enumerate() {
                    let response = ui.add_sized(
                        [ui.available_width(), 32.],
                        egui::Button::new(key.text(lang)).wrap().selected(i == 0),
                    );
                    if response.clicked() || (submit && i == 0) {
                        selected = Some((tab, key));
                    }
                }
            });
            if let Some((tab, key)) = selected {
                let page = GROUPS
                    .iter()
                    .flat_map(|(_, pages)| *pages)
                    .any(|p| p.key == key);
                self.navigate(
                    tab,
                    (!page && !matches!(key, K::Achievements | K::Wardrobe | K::Studio)).then_some(key),
                );
            }
            return;
        }
        let available_update = self
            .update_status
            .lock()
            .ok()
            .and_then(|s| {
                s.info
                    .as_ref()
                    .filter(|i| i.has_update)
                    .map(|i| i.latest_version.clone())
            })
            .or_else(|| {
                crate::updater::cached_release_info()
                    .filter(|i| i.has_update)
                    .map(|i| i.latest_version)
            });
        egui::ScrollArea::vertical()
            .animated(false)
            .id_salt("navigation")
            .max_height(available)
            .show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 2.;
                for &(group, pages) in GROUPS {
                    ui.add_space(5.);
                    ui.label(
                        RichText::new(group.text(lang).to_uppercase())
                            .size(11.)
                            .strong()
                            .color(pal.ink_muted),
                    );
                    for page in pages {
                        let active = self.tab == page.tab
                            || (page.tab == SettingsTab::Skins
                                && matches!(
                                    self.tab,
                                    SettingsTab::Studio | SettingsTab::Achievements | SettingsTab::Wardrobe
                                ));
                        let has_update_badge =
                            page.tab == SettingsTab::Updates && available_update.is_some();
                        let icon = if active && self.tab == SettingsTab::Achievements {
                            NavIcon::Achievements
                        } else {
                            page.icon
                        };
                        let lbl = page.key.text(lang);
                        let (rect, mut resp) = ui.allocate_exact_size(
                            Vec2::new(
                                ui.available_width(),
                                ((available - 100.) / 28. - 1.).floor().clamp(14., 18.) * 2.,
                            ),
                            Sense::click(),
                        );
                        resp = resp.on_hover_cursor(egui::CursorIcon::PointingHand);
                        let fill = if active {
                            pal.accent_soft
                        } else if has_update_badge {
                            pal.success_soft
                        } else if resp.hovered() {
                            pal.field_bg
                        } else {
                            Color32::TRANSPARENT
                        };
                        let fg = if active {
                            pal.accent
                        } else if has_update_badge {
                            pal.success
                        } else if resp.hovered() {
                            pal.ink
                        } else {
                            pal.ink_secondary
                        };
                        let p = ui.painter();
                        if fill != Color32::TRANSPARENT {
                            p.rect_filled(rect, CornerRadius::same(18), fill);
                        }
                        if has_update_badge && !active {
                            let border_alpha = if resp.hovered() { 180 } else { 95 };
                            let [r, g, b, _] = pal.success.to_array();
                            p.rect_stroke(
                                rect.shrink(0.5),
                                CornerRadius::same(18),
                                Stroke::new(1.0_f32, Color32::from_rgba_unmultiplied(r, g, b, border_alpha)),
                                StrokeKind::Inside,
                            );
                        }
                        let icon_rect = Rect::from_center_size(
                            rect.left_center() + Vec2::new(ICON_X, 0.),
                            Vec2::new(16.0, 16.0),
                        );
                        draw_nav_icon(p, icon_rect, icon, fg);
                        // Segoe UI has extra space above its visible glyphs.
                        p.text(
                            rect.left_center() + Vec2::new(LABEL_X, -1.5),
                            egui::Align2::LEFT_CENTER,
                            lbl,
                            egui::FontId::proportional(13.0),
                            fg,
                        );
                        if has_update_badge {
                            if let Some(ref ver) = available_update {
                                let badge_text = format!("v{ver}");
                                let badge_font = egui::FontId::proportional(10.5);
                                let badge_ink = if pal.dark {
                                    Color32::from_rgb(0x0c, 0x1d, 0x13)
                                } else {
                                    Color32::WHITE
                                };
                                let galley = p.layout_no_wrap(badge_text, badge_font, badge_ink);
                                let bw = (galley.size().x + 12.0).ceil();
                                let bh = 18.0;
                                let badge_rect = Rect::from_min_size(
                                    Pos2::new(rect.right() - bw - 8.0, rect.center().y - bh * 0.5),
                                    Vec2::new(bw, bh),
                                );
                                p.rect_filled(badge_rect, CornerRadius::same(9), pal.success);
                                p.galley(
                                    Pos2::new(
                                        badge_rect.center().x - galley.size().x * 0.5,
                                        badge_rect.center().y - galley.size().y * 0.5 - 0.5,
                                    ),
                                    galley,
                                    badge_ink,
                                );
                            }
                        }

                        if active && self.search.reveal {
                            resp.scroll_to_me(None);
                            self.search.repaint = true;
                            self.search.reveal = false;
                        }
                        if resp.clicked() {
                            self.navigate(page.tab, None);
                        }
                    }
                }
            });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn search_both_locales_and_deep_links() {
        for (query, tab, target) in [
            ("звук", SettingsTab::General, K::Sound),
            ("курсор", SettingsTab::Finder, K::Finder),
            ("БУФЕР", SettingsTab::Smart, K::Clipboard),
            ("слоты", SettingsTab::Smart, K::Slots),
            ("clipboard slots", SettingsTab::Smart, K::Slots),
            (" clipboard ", SettingsTab::Smart, K::Clipboard),
            ("звук телеф", SettingsTab::Remote, K::Audio),
            ("ПРОМПТ", SettingsTab::Studio, K::Studio),
            (
                "ачивки",
                SettingsTab::from_name("achievements"),
                K::Achievements,
            ),
            ("сводка", SettingsTab::Stats, K::Summary),
            ("hotkey cursor", SettingsTab::Finder, K::FinderKey),
            ("автозапуск", SettingsTab::General, K::Startup),
        ] {
            assert_eq!(results(query).first(), Some(&(tab, target)), "{query}");
        }
        assert!(results("   ").is_empty());
        assert!(results("no_such_setting").is_empty());
        assert!(is_windows_only_target(K::PrtSc));
        assert!(is_windows_only_target(K::Banner));
        assert!(is_windows_only_target(K::MuteSysNotif));
        assert!(!is_windows_only_target(K::Region));
        if cfg!(windows) {
            assert!(results("printscreen").iter().any(|&(_, k)| k == K::PrtSc));
            assert!(results("toast").iter().any(|&(_, k)| k == K::Banner));
        } else {
            assert!(!results("printscreen").iter().any(|&(_, k)| k == K::PrtSc));
            assert!(!results("toast").iter().any(|&(_, k)| k == K::Banner));
            assert!(!results("mute system").iter().any(|&(_, k)| k == K::MuteSysNotif));
        }
    }
}
