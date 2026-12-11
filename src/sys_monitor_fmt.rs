use crate::i18n::Lang;
use crate::storage::SysMonitorMetrics;
use crate::sys_monitor::SysMetricsPayload;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LevelClass {
    Ok,
    Warn,
    Crit,
    Good,
}

#[derive(Clone, Debug)]
pub struct HudRow {
    pub label: String,
    pub pct: Option<f32>,
    pub value: String,
    pub level: LevelClass,
    pub is_bar: bool,
}

pub fn has_any_enabled_metric(m: &SysMonitorMetrics) -> bool {
    m.cpu
        || m.ram
        || m.gpu
        || m.vram
        || m.disk_io
        || m.disk_space
        || m.net
        || m.battery
        || m.uptime
}

fn load_level(pct: f32) -> LevelClass {
    if pct >= 90.0 {
        LevelClass::Crit
    } else if pct >= 70.0 {
        LevelClass::Warn
    } else {
        LevelClass::Ok
    }
}

fn battery_level(pct: u8) -> LevelClass {
    if pct <= 15 {
        LevelClass::Crit
    } else if pct <= 30 {
        LevelClass::Warn
    } else {
        LevelClass::Good
    }
}

fn format_gb(gb: f32) -> String {
    if gb >= 1000.0 {
        format!("{:.1}T", gb / 1024.0)
    } else if gb >= 100.0 {
        format!("{}G", gb.round() as i32)
    } else {
        format!("{gb:.1}G")
    }
}

fn format_gb_compact(gb: f32) -> String {
    if gb >= 100.0 {
        format!("{}", gb.round() as i32)
    } else {
        format!("{gb:.1}")
    }
}

fn format_net_speed(kbs: f32) -> String {
    if kbs >= 1024.0 * 100.0 {
        format!("{}M", (kbs / 1024.0).round() as i32)
    } else if kbs >= 1024.0 {
        format!("{:.1}M", kbs / 1024.0)
    } else if kbs >= 10.0 {
        format!("{}K", kbs.round() as i32)
    } else if kbs >= 0.5 {
        format!("{}K", kbs.round() as i32)
    } else {
        "0K".to_string()
    }
}

fn format_disk_rate(mbs: f32) -> String {
    if mbs >= 100.0 {
        format!("{}M", mbs.round() as i32)
    } else if mbs >= 1.0 {
        format!("{mbs:.1}M")
    } else if mbs >= 0.05 {
        format!("{}K", (mbs * 1024.0).round() as i32)
    } else {
        "0M".to_string()
    }
}

fn format_uptime(sec: u64, lang: Lang) -> String {
    let total_min = sec / 60;
    let days = total_min / (60 * 24);
    let hours = (total_min % (60 * 24)) / 60;
    let mins = total_min % 60;
    match lang {
        Lang::En => {
            if days > 0 {
                format!("{days}d {hours}h")
            } else if hours > 0 {
                format!("{hours}h {mins}m")
            } else {
                format!("{mins}m")
            }
        }
        Lang::Ru => {
            if days > 0 {
                format!("{days}д {hours}ч")
            } else if hours > 0 {
                format!("{hours}ч {mins}м")
            } else {
                format!("{mins}м")
            }
        }
    }
}

pub fn build_hud_rows(
    data: Option<&SysMetricsPayload>,
    m: &SysMonitorMetrics,
    lang: Lang,
    show_battery_hint: bool,
) -> Vec<HudRow> {
    let mut rows = Vec::new();
    let Some(data) = data else {
        return rows;
    };

    if m.cpu {
        rows.push(HudRow {
            label: "CPU".to_string(),
            pct: Some(data.cpu_pct),
            value: format!("{}%", data.cpu_pct.round() as i32),
            level: load_level(data.cpu_pct),
            is_bar: true,
        });
    }

    if m.ram {
        let val = if data.ram_total_gb > 0.0 {
            format!(
                "{}/{}G",
                format_gb_compact(data.ram_used_gb),
                data.ram_total_gb.round() as i32
            )
        } else {
            format!("{}%", data.ram_pct.round() as i32)
        };
        rows.push(HudRow {
            label: "RAM".to_string(),
            pct: Some(data.ram_pct),
            value: val,
            level: load_level(data.ram_pct),
            is_bar: true,
        });
    }

    if m.gpu {
        match data.gpu_pct {
            Some(pct) => rows.push(HudRow {
                label: "GPU".to_string(),
                pct: Some(pct),
                value: format!("{}%", pct.round() as i32),
                level: load_level(pct),
                is_bar: true,
            }),
            None => rows.push(HudRow {
                label: "GPU".to_string(),
                pct: None,
                value: "—".to_string(),
                level: LevelClass::Ok,
                is_bar: true,
            }),
        }
    }

    if m.vram {
        match (data.vram_used_gb, data.vram_total_gb) {
            (Some(u), Some(t)) if t > 0.0 => {
                let pct = data.vram_pct.unwrap_or((u / t) * 100.0);
                rows.push(HudRow {
                    label: "VRM".to_string(),
                    pct: Some(pct),
                    value: format!("{}/{}G", format_gb_compact(u), t.round() as i32),
                    level: load_level(pct),
                    is_bar: true,
                });
            }
            (Some(u), _) => rows.push(HudRow {
                label: "VRM".to_string(),
                pct: None,
                value: format_gb(u),
                level: LevelClass::Ok,
                is_bar: false,
            }),
            _ => rows.push(HudRow {
                label: "VRM".to_string(),
                pct: None,
                value: "—".to_string(),
                level: LevelClass::Ok,
                is_bar: true,
            }),
        }
    }

    if m.disk_space {
        let lbl = if data.disk_letter.is_empty() {
            "C:".to_string()
        } else {
            data.disk_letter.clone()
        };
        match (data.disk_used_pct, data.disk_free_gb) {
            (Some(pct), Some(free)) => rows.push(HudRow {
                label: lbl,
                pct: Some(pct),
                value: format!("{}% · {}", pct.round() as i32, format_gb(free)),
                level: load_level(pct),
                is_bar: true,
            }),
            _ => rows.push(HudRow {
                label: lbl,
                pct: None,
                value: "—".to_string(),
                level: LevelClass::Ok,
                is_bar: true,
            }),
        }
    }

    if m.disk_io {
        rows.push(HudRow {
            label: "IO".to_string(),
            pct: None,
            value: format!(
                "R {} · W {}",
                format_disk_rate(data.disk_read_mbs),
                format_disk_rate(data.disk_write_mbs)
            ),
            level: LevelClass::Ok,
            is_bar: false,
        });
    }

    if m.net {
        rows.push(HudRow {
            label: "NET".to_string(),
            pct: None,
            value: format!(
                "↓{} ↑{}",
                format_net_speed(data.net_down_kbs),
                format_net_speed(data.net_up_kbs)
            ),
            level: LevelClass::Ok,
            is_bar: false,
        });
    }

    if m.battery {
        if let Some(pct) = data.battery_pct {
            let text = if data.battery_charging {
                format!("{pct}%⚡")
            } else {
                format!("{pct}%")
            };
            rows.push(HudRow {
                label: "BAT".to_string(),
                pct: Some(pct as f32),
                value: text,
                level: battery_level(pct),
                is_bar: true,
            });
        } else if show_battery_hint {
            rows.push(HudRow {
                label: "BAT".to_string(),
                pct: None,
                value: match lang {
                    Lang::Ru => "нет АКБ".to_string(),
                    Lang::En => "no battery".to_string(),
                },
                level: LevelClass::Ok,
                is_bar: false,
            });
        }
    }

    if m.uptime {
        rows.push(HudRow {
            label: "UP".to_string(),
            pct: None,
            value: format_uptime(data.uptime_sec, lang),
            level: LevelClass::Ok,
            is_bar: false,
        });
    }

    rows
}
