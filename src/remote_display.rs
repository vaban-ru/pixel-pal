//! LAN Remote Display server for Android companion phones/tablets.
//! - TCP WebSocket server (pure std + tungstenite, zero async runtime overhead)
//! - UDP LAN discovery beacon + instant probe response
//! - Single active paired device with QR / 6-digit PIN pairing + persistent token auth
//! - Latest-value coalescing outbox for compressed 180x158 pixel frames, JSON state, Hub, and SFX

use std::collections::VecDeque;
use std::io::{ErrorKind, Write};
use std::net::{Ipv4Addr, SocketAddr, TcpListener, TcpStream, UdpSocket};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use flate2::write::ZlibEncoder;
use flate2::Compression;
use serde::{Deserialize, Serialize};
use tungstenite::protocol::frame::coding::CloseCode;
use tungstenite::protocol::CloseFrame;
use tungstenite::{accept, Message, WebSocket};

use crate::events::{AppEvent, EventBus};
use crate::skin_engine::Rgba;
use crate::sound::SoundKind;

pub const DEFAULT_WS_PORT: u16 = 47831;
pub const DISCOVERY_UDP_PORT: u16 = 47832;
pub const PROTOCOL_VERSION: u32 = 1;

const FRAME_MAGIC: u8 = 0x01;
const FRAME_FLAG_SLEEP: u8 = 0x01;

#[derive(Debug, Clone)]
pub enum RemoteCommand {
    ClientConnected { device_name: String },
    ClientDisconnected,
    PetTap,
    PetShake,
    BubbleClose(usize),
    BubbleCopy(usize),
    BubbleBodyClick(usize),
    BubbleAction(usize, String),
    MediaControl(String),
    HubRequest,
    HubClear(String),
    HubNotifClick(usize),
    HubNotifCopy(usize),
    HubClipCopy(usize),
    ToggleDnd,
    ToggleAway,
    ResetBreak,
    ToggleSysMonitor,
}

#[derive(Debug, Clone)]
pub struct RemoteStatus {
    pub enabled: bool,
    pub running: bool,
    pub port: u16,
    pub pin: String,
    pub token: String,
    pub pc_name: String,
    pub local_ips: Vec<String>,
    pub connected_device: Option<String>,
    pub qr_uri: String,
    pub last_error: Option<String>,
}

struct Outbox {
    pending_frame: Option<Vec<u8>>,
    pending_state: Option<String>,
    pending_hub: Option<String>,
    pending_skin: Option<String>,
    pending_sounds: VecDeque<String>,
    cached_frame: Option<Vec<u8>>,
    cached_state: Option<String>,
    cached_hub: Option<String>,
    cached_skin: Option<String>,
    last_frame_hash: u64,
    last_frame_at: Instant,
    last_state_hash: u64,
    last_skin_hash: u64,
    kick_active: bool,
}

impl Outbox {
    fn new() -> Self {
        Self {
            pending_frame: None,
            pending_state: None,
            pending_hub: None,
            pending_skin: None,
            pending_sounds: VecDeque::new(),
            cached_frame: None,
            cached_state: None,
            cached_hub: None,
            cached_skin: None,
            last_frame_hash: 0,
            last_frame_at: Instant::now() - Duration::from_secs(10),
            last_state_hash: 0,
            last_skin_hash: 0,
            kick_active: false,
        }
    }
}

struct SharedState {
    enabled: bool,
    running: bool,
    port: u16,
    pin: String,
    token: String,
    pc_name: String,
    skin_name: String,
    connected_device: Option<String>,
    last_error: Option<String>,
}

#[derive(Clone)]
pub struct RemoteServerHandle {
    shared: Arc<Mutex<SharedState>>,
    outbox: Arc<Mutex<Outbox>>,
    connected: Arc<AtomicBool>,
    active_session_id: Arc<AtomicU64>,
    next_session_id: Arc<AtomicU64>,
    bus: EventBus,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct DiscoveryBeacon {
    app: &'static str,
    v: u32,
    pc_name: String,
    ws_port: u16,
    skin_name: String,
    paired: bool,
}

#[derive(Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
enum ClientMsg {
    Pair {
        pin: String,
        #[serde(default, rename = "deviceName")]
        device_name: String,
    },
    Auth {
        token: String,
        #[serde(default, rename = "deviceName")]
        device_name: String,
    },
    Ping,
    PetTap,
    PetShake,
    BubbleClose {
        index: usize,
    },
    BubbleCopy {
        index: usize,
    },
    BubbleBodyClick {
        index: usize,
    },
    BubbleAction {
        index: usize,
        #[serde(rename = "actionId")]
        action_id: String,
    },
    Media {
        cmd: String,
    },
    HubRequest,
    HubClear {
        tab: String,
    },
    HubNotifClick {
        index: usize,
    },
    HubNotifCopy {
        index: usize,
    },
    HubClipCopy {
        index: usize,
    },
    ToggleDnd,
    ToggleAway,
    ResetBreak,
    ToggleSysMonitor,
}

fn splitmix64(state: &mut u64) -> u64 {
    *state = state.wrapping_add(0x9e3779b97f4a7c15);
    let mut z = *state;
    z = (z ^ (z >> 30)).wrapping_mul(0xbf58476d1ce4e5b9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94d049bb133111eb);
    z ^ (z >> 31)
}

fn rand_seed() -> u64 {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos() as u64)
        .unwrap_or(0x1234_5678_9abc_def0);
    let pid = std::process::id() as u64;
    let stack_var = 0u64;
    let addr = (&stack_var as *const u64) as u64;
    nanos ^ (pid.rotate_left(17)) ^ addr.rotate_left(29)
}

pub fn generate_token() -> String {
    let mut st = rand_seed();
    let a = splitmix64(&mut st);
    let b = splitmix64(&mut st);
    format!("{a:016x}{b:016x}")
}

pub fn generate_pin() -> String {
    let mut st = rand_seed().wrapping_add(0x55aa_33cc);
    let num = splitmix64(&mut st) % 1_000_000;
    format!("{num:06}")
}

fn fnv1a_bytes(bytes: &[u8]) -> u64 {
    let mut h: u64 = 0xcbf29ce484222325;
    for &b in bytes {
        h ^= b as u64;
        h = h.wrapping_mul(0x100000001b3);
    }
    h
}

fn get_pc_name() -> String {
    std::env::var("COMPUTERNAME")
        .ok()
        .filter(|s| !s.trim().is_empty())
        .unwrap_or_else(|| "Windows PC".to_string())
}

fn primary_outbound_ipv4() -> Option<Ipv4Addr> {
    for target in ["192.168.1.1:80", "10.0.0.1:80", "172.16.0.1:80", "8.8.8.8:80"] {
        if let Ok(sock) = UdpSocket::bind("0.0.0.0:0") {
            if sock.connect(target).is_ok() {
                if let Ok(SocketAddr::V4(v4)) = sock.local_addr() {
                    let ip = *v4.ip();
                    if !ip.is_loopback() && !ip.is_unspecified() && !ip.is_link_local() {
                        return Some(ip);
                    }
                }
            }
        }
    }
    None
}

fn ip_lan_priority(ip: Ipv4Addr) -> u8 {
    let [a, b, c, d] = ip.octets();
    // Real home/office Wi-Fi & Ethernet LAN ranges first
    if a == 192 && b == 168 {
        // Deprioritize common virtual host-only / ICS bridges (.56.1 VirtualBox, .137.1 Windows hotspot)
        if (c == 56 || c == 137) && d == 1 {
            return 2;
        }
        return 0;
    }
    if a == 10 {
        return 1;
    }
    // 172.16.0.0/12 is commonly WSL2 / Hyper-V / Docker / VPN virtual switches
    if a == 172 && (16..=31).contains(&b) {
        return 3;
    }
    4
}

pub fn list_local_ipv4s() -> Vec<String> {
    use windows::Win32::NetworkManagement::IpHelper::{GetIpAddrTable, MIB_IPADDRTABLE};

    let mut ips: Vec<Ipv4Addr> = Vec::new();
    let primary = primary_outbound_ipv4();
    if let Some(p) = primary {
        ips.push(p);
    }

    unsafe {
        let mut size: u32 = 0;
        let _ = GetIpAddrTable(None, &mut size, false);
        if size > 0 {
            let mut buf = vec![0u8; size as usize];
            let ptr = buf.as_mut_ptr() as *mut MIB_IPADDRTABLE;
            if GetIpAddrTable(Some(ptr), &mut size, false) == 0 {
                let count = (*ptr).dwNumEntries as usize;
                let base = std::ptr::addr_of!((*ptr).table) as *const windows::Win32::NetworkManagement::IpHelper::MIB_IPADDRROW_XP;
                for i in 0..count {
                    let row = *base.add(i);
                    let ip = Ipv4Addr::from(row.dwAddr.to_ne_bytes());
                    if !ip.is_loopback()
                        && !ip.is_unspecified()
                        && !ip.is_link_local()
                        && !ips.contains(&ip)
                        && ip.is_private()
                    {
                        ips.push(ip);
                    }
                }
            }
        }
    }

    // Sort so real LAN (192.168.x.x) always comes before VPN/WSL/Hyper-V (172.16-31.x.x)
    ips.sort_by_key(|&ip| (ip_lan_priority(ip), if Some(ip) == primary { 0u8 } else { 1u8 }));

    if ips.is_empty() {
        ips.push(Ipv4Addr::LOCALHOST);
    }
    ips.into_iter().map(|ip| ip.to_string()).collect()
}

fn url_encode_component(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for b in s.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(b as char);
            }
            _ => out.push_str(&format!("%{b:02X}")),
        }
    }
    out
}

fn build_qr_uri(ips: &[String], port: u16, pin: &str, pc_name: &str) -> String {
    let hosts = ips.iter().take(6).cloned().collect::<Vec<_>>().join(",");
    format!(
        "pixelpal://pair?hosts={}&port={}&pin={}&name={}",
        hosts,
        port,
        pin,
        url_encode_component(pc_name)
    )
}

impl RemoteServerHandle {
    pub fn start(
        bus: EventBus,
        enabled: bool,
        port: u16,
        token: String,
        skin_name: String,
    ) -> Self {
        let effective_port = if port == 0 { DEFAULT_WS_PORT } else { port };
        let effective_token = if token.trim().is_empty() {
            generate_token()
        } else {
            token
        };
        let pin = generate_pin();
        let pc_name = get_pc_name();

        let shared = Arc::new(Mutex::new(SharedState {
            enabled,
            running: false,
            port: effective_port,
            pin,
            token: effective_token,
            pc_name,
            skin_name,
            connected_device: None,
            last_error: None,
        }));
        let outbox = Arc::new(Mutex::new(Outbox::new()));
        let connected = Arc::new(AtomicBool::new(false));
        let active_session_id = Arc::new(AtomicU64::new(0));
        let next_session_id = Arc::new(AtomicU64::new(1));

        let handle = Self {
            shared,
            outbox,
            connected,
            active_session_id,
            next_session_id,
            bus,
        };

        let ws_handle = handle.clone();
        std::thread::Builder::new()
            .name("pixel-pal-remote-ws".to_string())
            .spawn(move || run_ws_listener(ws_handle))
            .ok();

        let udp_handle = handle.clone();
        std::thread::Builder::new()
            .name("pixel-pal-remote-udp".to_string())
            .spawn(move || run_udp_discovery(udp_handle))
            .ok();

        handle
    }

    pub fn is_connected(&self) -> bool {
        self.connected.load(Ordering::Acquire)
    }

    pub fn set_enabled(&self, enabled: bool) {
        if let Ok(mut st) = self.shared.lock() {
            st.enabled = enabled;
        }
        if !enabled {
            if let Ok(mut ob) = self.outbox.lock() {
                ob.kick_active = true;
            }
        }
    }

    pub fn set_skin_name(&self, name: String) {
        if let Ok(mut st) = self.shared.lock() {
            st.skin_name = name;
        }
    }

    pub fn regenerate_pin(&self) -> String {
        let pin = generate_pin();
        if let Ok(mut st) = self.shared.lock() {
            st.pin = pin.clone();
        }
        pin
    }

    pub fn unpair_and_reset(&self) -> (String, String) {
        let token = generate_token();
        let pin = generate_pin();
        if let Ok(mut st) = self.shared.lock() {
            st.token = token.clone();
            st.pin = pin.clone();
        }
        if let Ok(mut ob) = self.outbox.lock() {
            ob.kick_active = true;
        }
        (token, pin)
    }

    pub fn status(&self) -> RemoteStatus {
        let ips = list_local_ipv4s();
        let st = self.shared.lock().unwrap();
        let qr_uri = build_qr_uri(&ips, st.port, &st.pin, &st.pc_name);
        RemoteStatus {
            enabled: st.enabled,
            running: st.running,
            port: st.port,
            pin: st.pin.clone(),
            token: st.token.clone(),
            pc_name: st.pc_name.clone(),
            local_ips: ips,
            connected_device: st.connected_device.clone(),
            qr_uri,
            last_error: st.last_error.clone(),
        }
    }

    pub fn push_frame(&self, pixels: &[Rgba], width: u16, height: u16, is_sleep: bool) {
        if !self.is_connected() {
            return;
        }
        let now = Instant::now();

        // Fast check under lock for rate limit and hash
        let raw_len = pixels.len() * 4;
        let mut raw = Vec::with_capacity(raw_len);
        for p in pixels {
            raw.push(p.0);
            raw.push(p.1);
            raw.push(p.2);
            raw.push(p.3);
        }
        let hash = fnv1a_bytes(&raw) ^ if is_sleep { 1 } else { 0 };

        {
            let Ok(ob) = self.outbox.lock() else { return };
            if ob.last_frame_hash == hash {
                return;
            }
            if now.duration_since(ob.last_frame_at) < Duration::from_millis(36) {
                return;
            }
        }

        // Compress outside lock
        let mut enc = ZlibEncoder::new(Vec::with_capacity(4096), Compression::fast());
        if enc.write_all(&raw).is_err() {
            return;
        }
        let Ok(compressed) = enc.finish() else { return };

        let mut packet = Vec::with_capacity(8 + compressed.len());
        packet.push(FRAME_MAGIC);
        packet.push(if is_sleep { FRAME_FLAG_SLEEP } else { 0 });
        packet.extend_from_slice(&width.to_le_bytes());
        packet.extend_from_slice(&height.to_le_bytes());
        packet.extend_from_slice(&0u16.to_le_bytes());
        packet.extend_from_slice(&compressed);

        if let Ok(mut ob) = self.outbox.lock() {
            ob.last_frame_hash = hash;
            ob.last_frame_at = now;
            ob.cached_frame = Some(packet.clone());
            ob.pending_frame = Some(packet);
        }
    }

    pub fn push_state_json(&self, json: String, force: bool) {
        let hash = fnv1a_bytes(json.as_bytes());
        if let Ok(mut ob) = self.outbox.lock() {
            if !force && ob.last_state_hash == hash {
                return;
            }
            ob.last_state_hash = hash;
            ob.cached_state = Some(json.clone());
            if self.is_connected() {
                ob.pending_state = Some(json);
            }
        }
    }

    pub fn push_hub_json(&self, json: String) {
        if let Ok(mut ob) = self.outbox.lock() {
            ob.cached_hub = Some(json.clone());
            if self.is_connected() {
                ob.pending_hub = Some(json);
            }
        }
    }

    pub fn push_skin_sync_json(&self, json: String) {
        let hash = fnv1a_bytes(json.as_bytes());
        if let Ok(mut ob) = self.outbox.lock() {
            if ob.last_skin_hash == hash {
                return;
            }
            ob.last_skin_hash = hash;
            ob.cached_skin = Some(json.clone());
            if self.is_connected() {
                ob.pending_skin = Some(json);
            }
        }
    }

    pub fn push_sound(&self, kind: SoundKind) {
        if !self.is_connected() {
            return;
        }
        let kind_str = match kind {
            SoundKind::Click => "click",
            SoundKind::Notify => "notify",
            SoundKind::BreakSoft => "break_soft",
            SoundKind::BreakEscalated => "break_escalated",
        };
        let msg = format!("{{\"type\":\"sound\",\"kind\":\"{kind_str}\"}}");
        if let Ok(mut ob) = self.outbox.lock() {
            if ob.pending_sounds.len() < 8 {
                ob.pending_sounds.push_back(msg);
            }
        }
    }
}

fn run_ws_listener(handle: RemoteServerHandle) {
    loop {
        let (enabled, port) = {
            let st = handle.shared.lock().unwrap();
            (st.enabled, st.port)
        };
        if !enabled {
            if let Ok(mut st) = handle.shared.lock() {
                st.running = false;
            }
            std::thread::sleep(Duration::from_millis(250));
            continue;
        }

        let bind_addr = format!("0.0.0.0:{port}");
        let listener = match TcpListener::bind(&bind_addr) {
            Ok(l) => {
                let _ = l.set_nonblocking(true);
                if let Ok(mut st) = handle.shared.lock() {
                    st.running = true;
                    st.last_error = None;
                }
                l
            }
            Err(err) => {
                if let Ok(mut st) = handle.shared.lock() {
                    st.running = false;
                    st.last_error = Some(err.to_string());
                }
                std::thread::sleep(Duration::from_secs(2));
                continue;
            }
        };

        loop {
            let still_enabled = handle.shared.lock().map(|s| s.enabled).unwrap_or(false);
            if !still_enabled {
                break;
            }
            match listener.accept() {
                Ok((stream, _peer)) => {
                    let h = handle.clone();
                    std::thread::Builder::new()
                        .name("pixel-pal-ws-client".to_string())
                        .spawn(move || handle_ws_client(h, stream))
                        .ok();
                }
                Err(ref e) if e.kind() == ErrorKind::WouldBlock => {
                    std::thread::sleep(Duration::from_millis(60));
                }
                Err(_) => {
                    std::thread::sleep(Duration::from_millis(120));
                }
            }
        }
    }
}

fn handle_ws_client(handle: RemoteServerHandle, stream: TcpStream) {
    // On Windows (Winsock2), accepted sockets inherit non-blocking mode from the listener!
    // Switch back to blocking mode so tungstenite::accept() and timed reads work reliably.
    let _ = stream.set_nonblocking(false);
    let _ = stream.set_nodelay(true);
    let _ = stream.set_read_timeout(Some(Duration::from_secs(5)));
    let _ = stream.set_write_timeout(Some(Duration::from_secs(2)));

    let Ok(mut ws) = accept(stream) else {
        return;
    };

    // Wait for initial pair or auth message
    let first_msg = match ws.read() {
        Ok(Message::Text(txt)) => txt,
        _ => return,
    };

    let Ok(parsed) = serde_json::from_str::<ClientMsg>(&first_msg) else {
        let _ = ws.send(Message::Text(
            r#"{"type":"auth_err","reason":"bad_request"}"#.to_string(),
        ));
        let _ = ws.close(None);
        return;
    };

    let (ok, device_name, token, pc_name) = {
        let st = handle.shared.lock().unwrap();
        if !st.enabled {
            (false, String::new(), String::new(), st.pc_name.clone())
        } else {
            match parsed {
                ClientMsg::Pair { pin, device_name } => {
                    let clean_pin: String = pin.chars().filter(|c| c.is_ascii_digit()).collect();
                    let name = if device_name.trim().is_empty() {
                        "Android".to_string()
                    } else {
                        device_name.trim().chars().take(48).collect()
                    };
                    (clean_pin == st.pin, name, st.token.clone(), st.pc_name.clone())
                }
                ClientMsg::Auth { token: t, device_name } => {
                    let name = if device_name.trim().is_empty() {
                        "Android".to_string()
                    } else {
                        device_name.trim().chars().take(48).collect()
                    };
                    (t == st.token, name, st.token.clone(), st.pc_name.clone())
                }
                _ => (false, String::new(), String::new(), st.pc_name.clone()),
            }
        }
    };

    if !ok {
        let _ = ws.send(Message::Text(
            r#"{"type":"auth_err","reason":"invalid_credentials"}"#.to_string(),
        ));
        let _ = ws.close(None);
        return;
    }

    let ok_payload = serde_json::json!({
        "type": "auth_ok",
        "token": token,
        "pcName": pc_name,
        "protocolVersion": PROTOCOL_VERSION,
    });
    if ws.send(Message::Text(ok_payload.to_string())).is_err() {
        return;
    }

    // Claim active session slot (any previous client exits gracefully)
    let my_id = handle.next_session_id.fetch_add(1, Ordering::AcqRel);
    handle.active_session_id.store(my_id, Ordering::Release);
    handle.connected.store(true, Ordering::Release);
    if let Ok(mut st) = handle.shared.lock() {
        st.connected_device = Some(device_name.clone());
    }
    if let Ok(mut ob) = handle.outbox.lock() {
        ob.kick_active = false;
        // Reset hashes and enqueue cached snapshots for immediate first render
        ob.pending_state = ob.cached_state.clone();
        ob.pending_frame = ob.cached_frame.clone();
        ob.pending_hub = ob.cached_hub.clone();
        ob.pending_skin = ob.cached_skin.clone();
    }

    handle
        .bus
        .send(AppEvent::RemoteCommand(RemoteCommand::ClientConnected {
            device_name: device_name.clone(),
        }));

    let _ = ws
        .get_ref()
        .set_read_timeout(Some(Duration::from_millis(14)));
    let _ = ws
        .get_ref()
        .set_write_timeout(Some(Duration::from_millis(1500)));

    let mut last_rx = Instant::now();
    let mut last_ping = Instant::now();

    run_client_loop(&handle, &mut ws, my_id, &mut last_rx, &mut last_ping);

    // Clean up if we are still the active session
    if handle.active_session_id.load(Ordering::Acquire) == my_id {
        handle.connected.store(false, Ordering::Release);
        if let Ok(mut st) = handle.shared.lock() {
            st.connected_device = None;
        }
        handle
            .bus
            .send(AppEvent::RemoteCommand(RemoteCommand::ClientDisconnected));
    }
}

fn run_client_loop(
    handle: &RemoteServerHandle,
    ws: &mut WebSocket<TcpStream>,
    my_id: u64,
    last_rx: &mut Instant,
    last_ping: &mut Instant,
) {
    loop {
        if handle.active_session_id.load(Ordering::Acquire) != my_id {
            let _ = ws.close(Some(CloseFrame {
                code: CloseCode::Normal,
                reason: "replaced".into(),
            }));
            break;
        }
        let enabled = handle.shared.lock().map(|s| s.enabled).unwrap_or(false);
        if !enabled {
            let _ = ws.close(Some(CloseFrame {
                code: CloseCode::Normal,
                reason: "disabled".into(),
            }));
            break;
        }

        // Drain outbox
        let (kick, state_msg, hub_msg, skin_msg, frame_msg, sounds) = {
            let Ok(mut ob) = handle.outbox.lock() else {
                break;
            };
            let kick = ob.kick_active;
            if kick {
                ob.kick_active = false;
            }
            let st = ob.pending_state.take();
            let hb = ob.pending_hub.take();
            let sk = ob.pending_skin.take();
            let fr = ob.pending_frame.take();
            let mut snds = Vec::new();
            while let Some(s) = ob.pending_sounds.pop_front() {
                snds.push(s);
            }
            (kick, st, hb, sk, fr, snds)
        };

        if kick {
            let _ = ws.close(Some(CloseFrame {
                code: CloseCode::Policy,
                reason: "unpaired".into(),
            }));
            break;
        }

        if let Some(s) = state_msg {
            if ws.send(Message::Text(s)).is_err() {
                break;
            }
        }
        if let Some(h) = hub_msg {
            if ws.send(Message::Text(h)).is_err() {
                break;
            }
        }
        if let Some(sk) = skin_msg {
            if ws.send(Message::Text(sk)).is_err() {
                break;
            }
        }
        if let Some(f) = frame_msg {
            if ws.send(Message::Binary(f)).is_err() {
                break;
            }
        }
        for snd in sounds {
            if ws.send(Message::Text(snd)).is_err() {
                break;
            }
        }

        // Keepalive ping every 12s; drop dead peer after 32s silence
        let now = Instant::now();
        if now.duration_since(*last_ping) >= Duration::from_secs(12) {
            *last_ping = now;
            if ws.send(Message::Ping(vec![1, 2, 3, 4])).is_err() {
                break;
            }
        }
        if now.duration_since(*last_rx) >= Duration::from_secs(32) {
            break;
        }

        // Read incoming messages with short timeout
        match ws.read() {
            Ok(Message::Text(txt)) => {
                *last_rx = Instant::now();
                dispatch_client_text(handle, ws, &txt);
            }
            Ok(Message::Ping(p)) => {
                *last_rx = Instant::now();
                let _ = ws.send(Message::Pong(p));
            }
            Ok(Message::Pong(_)) => {
                *last_rx = Instant::now();
            }
            Ok(Message::Close(_)) => {
                break;
            }
            Ok(_) => {
                *last_rx = Instant::now();
            }
            Err(tungstenite::Error::Io(ref e))
                if e.kind() == ErrorKind::WouldBlock || e.kind() == ErrorKind::TimedOut => {}
            Err(_) => {
                break;
            }
        }
    }
}

fn dispatch_client_text(
    handle: &RemoteServerHandle,
    ws: &mut WebSocket<TcpStream>,
    txt: &str,
) {
    let Ok(msg) = serde_json::from_str::<ClientMsg>(txt) else {
        return;
    };
    let cmd = match msg {
        ClientMsg::Ping => {
            let _ = ws.send(Message::Text(r#"{"type":"pong"}"#.to_string()));
            return;
        }
        ClientMsg::PetTap => RemoteCommand::PetTap,
        ClientMsg::PetShake => RemoteCommand::PetShake,
        ClientMsg::BubbleClose { index } => RemoteCommand::BubbleClose(index),
        ClientMsg::BubbleCopy { index } => RemoteCommand::BubbleCopy(index),
        ClientMsg::BubbleBodyClick { index } => RemoteCommand::BubbleBodyClick(index),
        ClientMsg::BubbleAction { index, action_id } => {
            RemoteCommand::BubbleAction(index, action_id)
        }
        ClientMsg::Media { cmd } => RemoteCommand::MediaControl(cmd),
        ClientMsg::HubRequest => RemoteCommand::HubRequest,
        ClientMsg::HubClear { tab } => RemoteCommand::HubClear(tab),
        ClientMsg::HubNotifClick { index } => RemoteCommand::HubNotifClick(index),
        ClientMsg::HubNotifCopy { index } => RemoteCommand::HubNotifCopy(index),
        ClientMsg::HubClipCopy { index } => RemoteCommand::HubClipCopy(index),
        ClientMsg::ToggleDnd => RemoteCommand::ToggleDnd,
        ClientMsg::ToggleAway => RemoteCommand::ToggleAway,
        ClientMsg::ResetBreak => RemoteCommand::ResetBreak,
        ClientMsg::ToggleSysMonitor => RemoteCommand::ToggleSysMonitor,
        ClientMsg::Pair { .. } | ClientMsg::Auth { .. } => return,
    };
    handle.bus.send(AppEvent::RemoteCommand(cmd));
}

fn run_udp_discovery(handle: RemoteServerHandle) {
    let sock = match UdpSocket::bind(("0.0.0.0", DISCOVERY_UDP_PORT)) {
        Ok(s) => s,
        Err(_) => {
            // Fallback ephemeral socket if discovery port is busy; still broadcasts
            match UdpSocket::bind("0.0.0.0:0") {
                Ok(s) => s,
                Err(_) => return,
            }
        }
    };
    let _ = sock.set_broadcast(true);
    let _ = sock.set_nonblocking(true);

    let mut last_bcast = Instant::now() - Duration::from_secs(5);
    let mut buf = [0u8; 512];

    loop {
        let enabled = handle.shared.lock().map(|s| s.enabled).unwrap_or(false);
        if !enabled {
            std::thread::sleep(Duration::from_millis(300));
            continue;
        }

        let make_beacon = || -> Option<Vec<u8>> {
            let st = handle.shared.lock().ok()?;
            let b = DiscoveryBeacon {
                app: "pixel-pal",
                v: PROTOCOL_VERSION,
                pc_name: st.pc_name.clone(),
                ws_port: st.port,
                skin_name: st.skin_name.clone(),
                paired: st.connected_device.is_some(),
            };
            serde_json::to_vec(&b).ok()
        };

        // Respond immediately to discovery probes
        while let Ok((n, src)) = sock.recv_from(&mut buf) {
            if let Ok(text) = std::str::from_utf8(&buf[..n]) {
                if text.trim().starts_with("PIXELPAL_DISCOVER") {
                    if let Some(payload) = make_beacon() {
                        let _ = sock.send_to(&payload, src);
                    }
                }
            }
        }

        // Periodic broadcast every 1.6s
        if last_bcast.elapsed() >= Duration::from_millis(1600) {
            last_bcast = Instant::now();
            if let Some(payload) = make_beacon() {
                let _ = sock.send_to(&payload, ("255.255.255.255", DISCOVERY_UDP_PORT));
                // Also send to subnet broadcast for each local IPv4 (handles multi-NIC Windows hosts)
                for ip_str in list_local_ipv4s() {
                    if let Ok(ip) = ip_str.parse::<Ipv4Addr>() {
                        let [a, b, c, _] = ip.octets();
                        let sub = Ipv4Addr::new(a, b, c, 255);
                        let _ = sock.send_to(&payload, (sub, DISCOVERY_UDP_PORT));
                    }
                }
            }
        }

        std::thread::sleep(Duration::from_millis(80));
    }
}
