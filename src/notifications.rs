use quick_xml::events::Event;
use quick_xml::Reader;
use rusqlite::{Connection, OpenFlags};
use serde::Serialize;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime};
use crate::events::{AppEvent, EventBus};
use crate::storage::AppSettings;

#[derive(Debug, Clone, Serialize)]
pub struct WinNotification {
    pub id: i64,
    pub app_name: String,
    pub primary_id: String,
    pub title: String,
    pub body: String,
    pub launch_args: String,
    pub activation_type: String,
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

#[derive(Clone, Copy, PartialEq, Eq)]
struct DbSignature {
    db_mtime: Option<SystemTime>,
    db_len: u64,
    wal_mtime: Option<SystemTime>,
    wal_len: u64,
}

fn db_signature(db_path: &PathBuf) -> Option<DbSignature> {
    let wal = PathBuf::from(format!("{}-wal", db_path.display()));
    let m1 = std::fs::metadata(db_path).ok();
    let m2 = std::fs::metadata(&wal).ok();
    if m1.is_none() && m2.is_none() {
        return None;
    }
    Some(DbSignature {
        db_mtime: m1.as_ref().and_then(|m| m.modified().ok()),
        db_len: m1.as_ref().map(|m| m.len()).unwrap_or(0),
        wal_mtime: m2.as_ref().and_then(|m| m.modified().ok()),
        wal_len: m2.as_ref().map(|m| m.len()).unwrap_or(0),
    })
}

fn open_wpn_readonly(db_path: &PathBuf) -> Result<Connection, rusqlite::Error> {
    let conn = Connection::open_with_flags(
        db_path,
        OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX,
    )?;
    let _ = conn.busy_timeout(Duration::from_millis(250));
    let _ = conn.execute_batch(
        "PRAGMA cache_size = -64; PRAGMA mmap_size = 0; PRAGMA temp_store = MEMORY;",
    );
    Ok(conn)
}

fn clean_app_name(raw: &str, is_en: bool) -> String {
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
        return if is_en { "Mail" } else { "Почта" }.to_string();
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
    if lower.contains("antigravity") {
        return "Antigravity".to_string();
    }
    if lower.contains("cursor") {
        return "Cursor".to_string();
    }
    if lower.contains("screensketch") {
        return if is_en { "Snipping Tool" } else { "Ножницы" }.to_string();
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
        if is_en { "System" } else { "Система" }.to_string()
    } else {
        let mut chars = last_part.chars();
        match chars.next() {
            None => if is_en { "System" } else { "Система" }.to_string(),
            Some(first) => first.to_uppercase().collect::<String>() + chars.as_str(),
        }
    }
}

struct ParsedToast {
    title: String,
    body: String,
    launch_args: String,
    activation_type: String,
}

fn parse_toast_xml(payload: &[u8]) -> ParsedToast {
    let xml_str = String::from_utf8_lossy(payload);
    let mut reader = Reader::from_str(&xml_str);
    reader.config_mut().trim_text(true);

    let mut texts: Vec<String> = Vec::new();
    let mut launch_args = String::new();
    let mut activation_type = String::new();
    let mut in_text = false;
    let mut buf = Vec::new();

    loop {
        match reader.read_event_into(&mut buf) {
            Ok(Event::Start(ref e)) | Ok(Event::Empty(ref e)) if e.name().as_ref() == b"toast" => {
                for attr in e.attributes().flatten() {
                    let key = attr.key.as_ref();
                    if key.eq_ignore_ascii_case(b"launch") {
                        if let Ok(v) = attr.unescape_value() {
                            launch_args = v.into_owned();
                        }
                    } else if key.eq_ignore_ascii_case(b"activationType") {
                        if let Ok(v) = attr.unescape_value() {
                            activation_type = v.into_owned();
                        }
                    }
                }
            }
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
    ParsedToast {
        title,
        body,
        launch_args,
        activation_type,
    }
}

fn get_max_id(db_path: &PathBuf) -> Result<i64, rusqlite::Error> {
    let conn = open_wpn_readonly(db_path)?;
    conn.query_row("SELECT COALESCE(MAX(Id), 0) FROM Notification", [], |row| {
        row.get::<_, i64>(0)
    })
}

fn fetch_new_notifications(
    db_path: &PathBuf,
    last_id: i64,
    is_en: bool,
) -> Result<(Vec<(WinNotification, String)>, i64), rusqlite::Error> {
    let conn = open_wpn_readonly(db_path)?;
    let sql = "
        SELECT n.Id, COALESCE(h.PrimaryId, ''), n.Payload
        FROM Notification n
        LEFT JOIN NotificationHandler h ON n.HandlerId = h.RecordId
        WHERE n.Id > ?1 AND n.Type = 'toast'
        ORDER BY n.Id ASC
        LIMIT 20
    ";
    let mut stmt = conn.prepare(sql)?;

    let mut cursor = last_id;
    let mut out = Vec::new();
    for _batch in 0..10 {
        let rows = stmt.query_map([cursor], |row| {
            let id: i64 = row.get(0)?;
            let primary_id: String = row.get(1)?;
            let payload: Option<Vec<u8>> = row.get(2)?;
            Ok((id, primary_id, payload))
        })?;

        let mut row_count = 0usize;
        for row_res in rows {
            let (id, primary_id, payload_opt) = row_res?;
            row_count += 1;
            if id > cursor {
                cursor = id;
            }
            let Some(payload) = payload_opt else {
                continue;
            };
            let ParsedToast {
                mut title,
                body,
                launch_args,
                activation_type,
            } = parse_toast_xml(&payload);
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
                clean_app_name(&primary_id, is_en)
            };
            out.push((
                WinNotification {
                    id,
                    app_name,
                    primary_id: primary_id.clone(),
                    title,
                    body,
                    launch_args,
                    activation_type,
                },
                primary_id,
            ));
        }
        if row_count < 20 {
            break;
        }
    }
    Ok((out, cursor))
}

pub fn spawn_notification_watcher(bus: EventBus, settings: Arc<Mutex<AppSettings>>) {
    let _ = std::thread::Builder::new()
        .name("win-notifs".into())
        .stack_size(256 * 1024)
        .spawn(move || {
            let mut db_path: Option<PathBuf> = None;
            let mut last_id: Option<i64> = None;
            let mut last_sig: Option<DbSignature> = None;

            loop {
                let (enabled, replace_toasts, is_en) = settings
                    .lock()
                    .map(|s| (s.notifications_enabled, s.replace_windows_toasts, s.is_en()))
                    .unwrap_or((false, false, false));

                if !enabled {
                    last_id = None;
                    last_sig = None;
                    std::thread::sleep(Duration::from_millis(1000));
                    continue;
                }

                if db_path.as_ref().is_none_or(|p| !p.exists()) {
                    db_path = wpn_db_path();
                    last_id = None;
                    last_sig = None;
                    if db_path.is_none() {
                        std::thread::sleep(Duration::from_secs(2));
                        continue;
                    }
                }
                let path = db_path.as_ref().unwrap();

                let Some(cur_last_id) = last_id else {
                    if let Ok(max_id) = get_max_id(path) {
                        last_id = Some(max_id);
                        last_sig = db_signature(path);
                    }
                    std::thread::sleep(Duration::from_millis(700));
                    continue;
                };

                std::thread::sleep(Duration::from_millis(700));
                let current_sig = db_signature(path);
                if current_sig == last_sig {
                    continue;
                }

                if let Ok((new_items, next_id)) = fetch_new_notifications(path, cur_last_id, is_en) {
                    last_sig = current_sig;
                    if next_id > cur_last_id {
                        last_id = Some(next_id);
                    }
                    for (notif, primary_id) in new_items {
                        if replace_toasts {
                            crate::win_monitor::suppress_app_banner_if_new(&primary_id);
                        }
                        bus.send(AppEvent::WinNotification(notif));
                    }
                }
            }
        });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_toast_xml_extracts_launch_and_activation_type() {
        let chrome_xml = br#"<toast launch="0|0|Default|Chrome|0|https://www.avito.ru/|p#https://www.avito.ru/#015287&amp;x=1" scenario="reminder"><visual><binding template="ToastGeneric"><text>New message</text><text>Hello there</text></binding></visual></toast>"#;
        let parsed = parse_toast_xml(chrome_xml);
        assert_eq!(parsed.title, "New message");
        assert_eq!(parsed.body, "Hello there");
        assert_eq!(
            parsed.launch_args,
            "0|0|Default|Chrome|0|https://www.avito.ru/|p#https://www.avito.ru/#015287&x=1"
        );
        assert_eq!(parsed.activation_type, "");

        let proto_xml = br#"<toast launch="nvidiaapp://route/#nvapp/rewards" activationType="protocol"><visual><binding template="ToastGeneric"><text>Reward</text></binding></visual></toast>"#;
        let proto = parse_toast_xml(proto_xml);
        assert_eq!(proto.title, "Reward");
        assert_eq!(proto.launch_args, "nvidiaapp://route/#nvapp/rewards");
        assert_eq!(proto.activation_type, "protocol");
    }

    #[test]
    fn clean_app_name_respects_language() {
        assert_eq!(clean_app_name("Microsoft.OutlookForWindows", true), "Mail");
        assert_eq!(clean_app_name("Microsoft.OutlookForWindows", false), "Почта");
        assert_eq!(clean_app_name("Microsoft.ScreenSketch_8wekyb3d8bbwe!App", true), "Snipping Tool");
        assert_eq!(clean_app_name("Microsoft.ScreenSketch_8wekyb3d8bbwe!App", false), "Ножницы");
        assert_eq!(clean_app_name("...", true), "System");
        assert_eq!(clean_app_name("...", false), "Система");
    }
}
