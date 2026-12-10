use quick_xml::events::Event;
use quick_xml::Reader;
use rusqlite::{Connection, OpenFlags};
use serde::Serialize;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime};
use tauri::{AppHandle, Emitter};

use crate::storage::AppSettings;

#[derive(Debug, Clone, Serialize)]
pub struct WinNotification {
    pub id: i64,
    pub app_name: String,
    pub primary_id: String,
    pub title: String,
    pub body: String,
}

fn wpn_db_path() -> Option<PathBuf> {
    let local = std::env::var_os("LOCALAPPDATA")?;
    let path = PathBuf::from(local)
        .join("Microsoft")
        .join("Windows")
        .join("Notifications")
        .join("wpndatabase.db");
    if path.exists() {
        Some(path)
    } else {
        None
    }
}

fn db_mtime(db_path: &PathBuf) -> Option<SystemTime> {
    let wal = PathBuf::from(format!("{}-wal", db_path.display()));
    let m1 = std::fs::metadata(db_path).ok().and_then(|m| m.modified().ok());
    let m2 = std::fs::metadata(&wal).ok().and_then(|m| m.modified().ok());
    match (m1, m2) {
        (Some(a), Some(b)) => Some(a.max(b)),
        (Some(a), None) => Some(a),
        (None, Some(b)) => Some(b),
        (None, None) => None,
    }
}

fn open_wpn_readonly(db_path: &PathBuf) -> Result<Connection, rusqlite::Error> {
    let conn = Connection::open_with_flags(
        db_path,
        OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX,
    )?;
    let _ = conn.busy_timeout(Duration::from_millis(250));
    Ok(conn)
}

fn clean_app_name(raw: &str) -> String {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return "Windows".to_string();
    }
    let lower = trimmed.to_lowercase();
    if lower.contains("telegram") {
        return "Telegram".to_string();
    }
    if lower.contains("discord") {
        return "Discord".to_string();
    }
    if lower.contains("chrome") {
        return "Chrome".to_string();
    }
    if lower.contains("msedge") || lower.contains("edge") {
        return "Edge".to_string();
    }
    if lower.contains("firefox") {
        return "Firefox".to_string();
    }
    if lower.contains("slack") {
        return "Slack".to_string();
    }
    if lower.contains("whatsapp") {
        return "WhatsApp".to_string();
    }
    if lower.contains("outlook") || lower.contains("windowscommunicationsapps") {
        return "Почта".to_string();
    }
    if lower.contains("teams") {
        return "Teams".to_string();
    }
    if lower.contains("steam") {
        return "Steam".to_string();
    }
    if lower.contains("spotify") {
        return "Spotify".to_string();
    }
    if lower.contains("claude") {
        return "Claude".to_string();
    }
    if lower.contains("antigravity") {
        return "Antigravity".to_string();
    }
    if lower.contains("cursor") {
        return "Cursor".to_string();
    }
    if lower.contains("screensketch") {
        return "Ножницы".to_string();
    }
    if lower.contains("lightshot") {
        return "Lightshot".to_string();
    }
    if lower.contains("vscode") || lower.contains("visual studio code") {
        return "VS Code".to_string();
    }
    if lower.contains("powershell") {
        return "PowerShell".to_string();
    }
    if lower.contains("explorer") || lower.contains("windows.systemtoast") {
        return "Windows".to_string();
    }

    // Extract readable name from AUMID or file path
    let candidate = trimmed
        .rsplit('\\')
        .next()
        .unwrap_or(trimmed)
        .split('!')
        .next()
        .unwrap_or(trimmed)
        .split('_')
        .next()
        .unwrap_or(trimmed);

    let last_part = candidate
        .rsplit('.')
        .next()
        .unwrap_or(candidate)
        .trim_end_matches(".exe")
        .trim();

    if last_part.is_empty() {
        "Система".to_string()
    } else {
        let mut chars = last_part.chars();
        match chars.next() {
            None => "Система".to_string(),
            Some(first) => first.to_uppercase().collect::<String>() + chars.as_str(),
        }
    }
}

fn parse_toast_xml(payload: &[u8]) -> (String, String) {
    let xml_str = String::from_utf8_lossy(payload);
    let mut reader = Reader::from_str(&xml_str);
    reader.config_mut().trim_text(true);

    let mut texts: Vec<String> = Vec::new();
    let mut in_text = false;
    let mut buf = Vec::new();

    loop {
        match reader.read_event_into(&mut buf) {
            Ok(Event::Start(ref e)) if e.name().as_ref() == b"text" => {
                in_text = true;
            }
            Ok(Event::End(ref e)) if e.name().as_ref() == b"text" => {
                in_text = false;
            }
            Ok(Event::Text(e)) if in_text => {
                if let Ok(t) = e.unescape() {
                    let s = t.trim().to_string();
                    if !s.is_empty() {
                        texts.push(s);
                    }
                }
            }
            Ok(Event::Eof) => break,
            Err(_) => break,
            _ => {}
        }
        buf.clear();
    }

    let title = texts.first().cloned().unwrap_or_default();
    let body = if texts.len() > 1 {
        texts[1..].join(" — ")
    } else {
        String::new()
    };
    (title, body)
}

fn get_max_id(db_path: &PathBuf) -> i64 {
    let Ok(conn) = open_wpn_readonly(db_path) else {
        return 0;
    };
    conn.query_row("SELECT COALESCE(MAX(Id), 0) FROM Notification", [], |row| {
        row.get::<_, i64>(0)
    })
    .unwrap_or(0)
}

fn fetch_new_notifications(db_path: &PathBuf, last_id: i64) -> Vec<(WinNotification, String)> {
    let Ok(conn) = open_wpn_readonly(db_path) else {
        return Vec::new();
    };
    let sql = "
        SELECT n.Id, COALESCE(h.PrimaryId, ''), n.Payload
        FROM Notification n
        LEFT JOIN NotificationHandler h ON n.HandlerId = h.RecordId
        WHERE n.Id > ?1 AND n.Type = 'toast'
        ORDER BY n.Id ASC
        LIMIT 20
    ";
    let Ok(mut stmt) = conn.prepare(sql) else {
        return Vec::new();
    };
    let Ok(rows) = stmt.query_map([last_id], |row| {
        let id: i64 = row.get(0)?;
        let primary_id: String = row.get(1)?;
        let payload: Option<Vec<u8>> = row.get(2)?;
        Ok((id, primary_id, payload))
    }) else {
        return Vec::new();
    };

    let mut out = Vec::new();
    for item in rows.flatten() {
        let (id, primary_id, payload_opt) = item;
        let Some(payload) = payload_opt else {
            continue;
        };
        let (mut title, body) = parse_toast_xml(&payload);
        if title.is_empty() && body.is_empty() {
            continue;
        }
        // Classic Win32 tray balloons get an auto-generated PrimaryId like "NotifyIconGeneratedAumid_12345"
        // while the real app name is in the first <text> line (title)!
        let app_name = if primary_id.to_lowercase().contains("notifyicongeneratedaumid") {
            if !title.is_empty() && !body.is_empty() && title.chars().count() <= 32 {
                let promoted = title.clone();
                title.clear();
                promoted
            } else {
                "Windows".to_string()
            }
        } else {
            clean_app_name(&primary_id)
        };
        out.push((
            WinNotification {
                id,
                app_name,
                primary_id: primary_id.clone(),
                title,
                body,
            },
            primary_id,
        ));
    }
    out
}

pub fn spawn_notification_watcher(app: AppHandle, settings: Arc<Mutex<AppSettings>>) {
    std::thread::spawn(move || {
        let Some(db_path) = wpn_db_path() else {
            return;
        };
        let mut last_id = get_max_id(&db_path);
        let mut last_mtime = db_mtime(&db_path);

        loop {
            std::thread::sleep(Duration::from_millis(700));
            let current_mtime = db_mtime(&db_path);
            if current_mtime == last_mtime {
                continue;
            }
            last_mtime = current_mtime;

            let replace_toasts = settings
                .lock()
                .map(|s| s.replace_windows_toasts)
                .unwrap_or(false);

            let new_items = fetch_new_notifications(&db_path, last_id);
            for (notif, primary_id) in new_items {
                if notif.id > last_id {
                    last_id = notif.id;
                }
                if replace_toasts {
                    crate::win_monitor::suppress_app_banner_if_new(&primary_id);
                }
                let _ = app.emit("win-notification", &notif);
            }
        }
    });
}
