use super::{
    personal::{chip, controls},
    tg_text_input, Align, Palette,
};
use crate::i18n::{tr, Lang};
use chrono::{Datelike, Days, Months, NaiveDate};

#[derive(Default, Clone, Copy, PartialEq, Eq)]
pub(super) enum Period {
    Week,
    #[default]
    Thirty,
    Month,
    Quarter,
    Year,
    Custom,
    All,
}
#[derive(Default)]
pub(super) struct Filter {
    pub(super) period: Period,
    #[cfg(test)]
    pub(super) custom_button: egui::Pos2,
    offset: u32,
    start: String,
    end: String,
}

fn parse(s: &str) -> Option<NaiveDate> {
    let s = s.trim();
    if s.len() != 10 {
        return None;
    }
    NaiveDate::parse_from_str(s, "%d.%m.%Y")
        .or_else(|_| NaiveDate::parse_from_str(s, "%Y-%m-%d"))
        .ok()
        .filter(|d| d.year() > 0)
}

impl Filter {
    fn bounds(&self, now: NaiveDate) -> Option<(NaiveDate, NaiveDate)> {
        use Period::*;
        let start = match self.period {
            Week => now - Days::new(6),
            Thirty => now - Days::new(29),
            Month | Quarter | Year => {
                let n = match self.period {
                    Month => 1,
                    Quarter => 3,
                    _ => 12,
                };
                let base = now.with_day(1)?.with_month0(now.month0() / n * n)?;
                let start = base.checked_sub_months(Months::new(self.offset * n))?;
                let end = start.checked_add_months(Months::new(n))?.pred_opt()?;
                return Some((start, end.min(now)));
            }
            Custom => {
                let a = parse(&self.start)?;
                let b = parse(&self.end)?;
                return (a <= b).then_some((a, b));
            }
            All => NaiveDate::from_ymd_opt(1, 1, 1)?,
        };
        Some((start, now))
    }
    pub(super) fn show(
        &mut self,
        ui: &mut egui::Ui,
        p: Palette,
        l: Lang,
        now: NaiveDate,
    ) -> Option<(String, String)> {
        use Period::*;
        controls(ui, |ui| {
            for (period, ru, en) in [
                (Week, "7 дней", "7 days"),
                (Thirty, "30 дней", "30 days"),
                (Month, "Месяц", "Month"),
                (Quarter, "Квартал", "Quarter"),
                (Year, "Год", "Year"),
                (Custom, "Период", "Custom"),
                (All, "Всё время", "All time"),
            ] {
                let response = chip(ui, p, tr(l, ru, en), self.period == period);
                #[cfg(test)]
                if period == Custom {
                    self.custom_button = response.rect.center();
                }
                if response.clicked() {
                    if period == Custom && self.period != Custom {
                        if let Some((a, b)) = self.bounds(now) {
                            self.start = if self.period == All {
                                now - Days::new(29)
                            } else {
                                a
                            }
                            .format("%d.%m.%Y")
                            .to_string();
                            self.end = b.format("%d.%m.%Y").to_string();
                        }
                    }
                    self.period = period;
                    self.offset = 0;
                }
            }
        });
        if self.period == Custom {
            controls(ui, |ui| {
                for (id, label, s) in [
                    ("stats-from", tr(l, "С", "From"), &mut self.start),
                    ("stats-until", tr(l, "По", "To"), &mut self.end),
                ] {
                    ui.allocate_ui_with_layout(
                        egui::vec2(184., 40.),
                        egui::Layout::left_to_right(Align::Center),
                        |ui| {
                            ui.label(label);
                            tg_text_input(
                                ui,
                                p,
                                id,
                                s,
                                132.,
                                tr(l, "ДД.ММ.ГГГГ", "DD.MM.YYYY"),
                                egui::FontId::proportional(14.),
                                Align::Center,
                                Some(10),
                                parse(s).is_none(),
                            );
                        },
                    );
                }
            });
        }
        let calendar = matches!(self.period, Month | Quarter | Year);
        if calendar {
            controls(ui, |ui| {
                if chip(ui, p, "‹", false)
                    .on_hover_text(tr(l, "Предыдущий период", "Previous period"))
                    .clicked()
                    && self.bounds(now).is_some_and(|(a, _)| a.year() > 1) {
                        self.offset += 1;
                    }
                if let Some((a, b)) = self.bounds(now) {
                    ui.label(format!(
                        "{} – {}",
                        a.format("%d.%m.%Y"),
                        b.format("%d.%m.%Y")
                    ));
                }
                ui.add_enabled_ui(self.offset > 0, |ui| {
                    if chip(ui, p, "›", false)
                        .on_hover_text(tr(l, "Следующий период", "Next period"))
                        .clicked()
                    {
                        self.offset = self.offset.saturating_sub(1);
                    }
                    if chip(ui, p, tr(l, "Текущий", "Current"), false).clicked() {
                        self.offset = 0;
                    }
                });
            });
        }
        let Some((a, b)) = self.bounds(now) else {
            let msg = if parse(&self.start).is_none() || parse(&self.end).is_none() {
                tr(
                    l,
                    "Введи даты в формате ДД.ММ.ГГГГ",
                    "Enter dates as DD.MM.YYYY",
                )
            } else {
                tr(
                    l,
                    "Начало периода позже окончания",
                    "Start date is after end date",
                )
            };
            ui.colored_label(p.danger, msg);
            return None;
        };
        if matches!(self.period, Week | Thirty) {
            ui.weak(format!(
                "{} – {}",
                a.format("%d.%m.%Y"),
                b.format("%d.%m.%Y")
            ));
        }
        Some((a.to_string(), b.to_string()))
    }
}

#[test]
fn calendar_and_custom_ranges() {
    use Period::*;
    let now = parse("01.01.2025").unwrap();
    let mut f = Filter::default();
    assert_eq!(f.bounds(now), Some((parse("03.12.2024").unwrap(), now)));
    for (period, offset, a, b) in [
        (Month, 11, "01.02.2024", "29.02.2024"),
        (Quarter, 1, "01.10.2024", "31.12.2024"),
        (Year, 1, "01.01.2024", "31.12.2024"),
        (Week, 0, "26.12.2024", "01.01.2025"),
    ] {
        f.period = period;
        f.offset = offset;
        assert_eq!(f.bounds(now), Some((parse(a).unwrap(), parse(b).unwrap())));
    }
    f.period = Custom;
    f.start = "01.01.2025".into();
    f.end = "2025-01-01".into();
    assert_eq!(f.bounds(now), Some((now, now)));
    f.end = "31.12.2024".into();
    assert!(f.bounds(now).is_none());
    f.end = "31.02.2025".into();
    assert!(f.bounds(now).is_none());
}
