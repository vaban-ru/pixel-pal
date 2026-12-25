//! LAN Remote Display server for Android companion phones/tablets and optional iOS Safari PWA.
//! - Single-port HTTP + WebSocket server (pure std + tungstenite, zero async runtime overhead)
//! - Lazy worker threads & sockets: zero threads/sockets active when both Android Display & iOS PWA are off
//! - UDP LAN discovery beacon + instant probe response (active only while Android Display is enabled)
//! - Single active paired device with QR / 6-digit PIN pairing + persistent token auth
//! - Latest-value coalescing outbox for compressed 180x158 pixel frames, JSON state, Hub, and SFX

#[path = "ios_pwa.rs"]
mod ios_pwa;

use std::collections::hash_map::RandomState;
use std::collections::{HashMap, VecDeque};
use std::hash::{BuildHasher, Hash};
use std::io::{Cursor, ErrorKind, Read, Write};
use std::net::{IpAddr, Ipv4Addr, SocketAddr, TcpListener, TcpStream, UdpSocket};
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use flate2::{Compress, Compression, FlushCompress, Status};
use serde::{Deserialize, Serialize};
use tungstenite::protocol::frame::coding::CloseCode;
use tungstenite::protocol::{CloseFrame, WebSocketConfig};
use tungstenite::{accept_with_config, Message, WebSocket};

use crate::events::{AppEvent, EventBus};
use crate::skin_engine::Rgba;
use crate::sound::SoundKind;

pub const DEFAULT_WS_PORT: u16 = 47831;
pub const DISCOVERY_UDP_PORT: u16 = 47832;
pub const PROTOCOL_VERSION: u32 = 1;

const FRAME_MAGIC: u8 = 0x01;
const FRAME_FLAG_SLEEP: u8 = 0x01;
const MAX_CONCURRENT_CLIENTS: usize = 8;
const MAX_HTTP_HEADER_BYTES: usize = 8192;
const MAX_WS_INCOMING_BYTES: usize = 64 * 1024;
const LOCAL_IP_CACHE_TTL: Duration = Duration::from_secs(20);
const WORKER_STACK_SIZE: usize = 256 * 1024;
const CLIENT_STACK_SIZE: usize = 256 * 1024;
const PIN_MAX_ATTEMPTS: u32 = 5;
const PIN_LOCKOUT_DURATION: Duration = Duration::from_secs(60);
const PIN_IP_WINDOW: Duration = Duration::from_secs(60);
const PIN_IP_MAP_CAP: usize = 64;
const DEFAULT_DEVICE_NAME: &str = "External Display";

static RNG_COUNTER: AtomicU64 = AtomicU64::new(1);
type LocalIpCache = OnceLock<Mutex<Option<(Instant, Vec<String>)>>>;
static LOCAL_IP_CACHE: LocalIpCache = OnceLock::new();

fn lock_unpoison<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

#[derive(Debug, Clone)]
pub enum RemoteCommand {
    ClientConnected { device_name: String },
    ClientDisconnected,
    StateChanged,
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
    SetVolume(u8),
    ToggleMute,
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
    pending_frame: Option<Arc<[u8]>>,
    pending_state: Option<Arc<str>>,
    pending_hub: Option<Arc<str>>,
    pending_sounds: VecDeque<String>,
    cached_frame: Option<Arc<[u8]>>,
    cached_state: Option<Arc<str>>,
    cached_hub: Option<Arc<str>>,
    last_frame_hash: u64,
    last_frame_at: Option<Instant>,
    last_state_hash: u64,
    last_hub_hash: u64,
    kick_active: bool,
}

impl Outbox {
    fn new() -> Self {
        Self {
            pending_frame: None,
            pending_state: None,
            pending_hub: None,
            pending_sounds: VecDeque::new(),
            cached_frame: None,
            cached_state: None,
            cached_hub: None,
            last_frame_hash: 0,
            last_frame_at: Instant::now().checked_sub(Duration::from_secs(10)),
            last_state_hash: 0,
            last_hub_hash: 0,
            kick_active: false,
        }
    }
}

struct SharedState {
    enabled: bool,
    ios_pwa_enabled: bool,
    active_client_is_pwa: bool,
    running: bool,
    tcp_worker_active: bool,
    udp_worker_active: bool,
    port: u16,
    pin: String,
    token: String,
    failed_pin_attempts: u32,
    pin_locked_until: Option<Instant>,
    pin_failures_by_ip: HashMap<IpAddr, (u32, Instant)>,
    pc_name: String,
    skin_name: String,
    connected_device: Option<String>,
    last_error: Option<String>,
}

impl SharedState {
    fn any_enabled(&self) -> bool {
        self.enabled || self.ios_pwa_enabled
    }

    fn is_pin_locked(&mut self, peer_ip: Option<IpAddr>, now: Instant) -> bool {
        if let Some(until) = self.pin_locked_until {
            if now < until {
                return true;
            }
            self.pin_locked_until = None;
        }
        if let Some(ip) = peer_ip {
            if let Some(&(count, window_start)) = self.pin_failures_by_ip.get(&ip) {
                if now.duration_since(window_start) >= PIN_IP_WINDOW {
                    self.pin_failures_by_ip.remove(&ip);
                } else if count >= PIN_MAX_ATTEMPTS {
                    return true;
                }
            }
        }
        false
    }

    fn record_pin_failure(&mut self, peer_ip: Option<IpAddr>, now: Instant) -> bool {
        if let Some(ip) = peer_ip {
            if !self.pin_failures_by_ip.contains_key(&ip)
                && self.pin_failures_by_ip.len() >= PIN_IP_MAP_CAP
            {
                self.pin_failures_by_ip
                    .retain(|_, (_, start)| now.duration_since(*start) < PIN_IP_WINDOW);
                if self.pin_failures_by_ip.len() >= PIN_IP_MAP_CAP {
                    if let Some(oldest_ip) = self
                        .pin_failures_by_ip
                        .iter()
                        .min_by_key(|(_, (_, start))| *start)
                        .map(|(&k, _)| k)
                    {
                        self.pin_failures_by_ip.remove(&oldest_ip);
                    }
                }
            }
            let entry = self.pin_failures_by_ip.entry(ip).or_insert((0, now));
            if now.duration_since(entry.1) >= PIN_IP_WINDOW {
                *entry = (1, now);
            } else {
                entry.0 = entry.0.saturating_add(1);
            }
        }

        self.failed_pin_attempts = self.failed_pin_attempts.saturating_add(1);
        if self.failed_pin_attempts >= PIN_MAX_ATTEMPTS {
            self.pin_locked_until = Some(now + PIN_LOCKOUT_DURATION);
            let old_pin = self.pin.clone();
            let mut new_pin = generate_pin();
            if new_pin == old_pin {
                new_pin = generate_pin();
            }
            self.pin = new_pin;
            self.failed_pin_attempts = 0;
            return true;
        }
        false
    }

    fn clear_pin_lockout(&mut self) {
        self.failed_pin_attempts = 0;
        self.pin_locked_until = None;
        self.pin_failures_by_ip.clear();
    }
}

struct FrameCompressor {
    zlib: Compress,
    raw_buf: Vec<u8>,
    z_buf: Vec<u8>,
}

impl FrameCompressor {
    fn new() -> Self {
        Self {
            zlib: Compress::new(Compression::fast(), true),
            raw_buf: Vec::new(),
            z_buf: Vec::new(),
        }
    }

    #[cfg(test)]
    fn compress_frame(&mut self, pixels: &[Rgba], width: u16, height: u16, is_sleep: bool) -> Option<(u64, Vec<u8>)> {
        let raw_len = pixels.len() * 4;
        self.raw_buf.clear();
        if self.raw_buf.capacity() < raw_len {
            self.raw_buf.reserve(raw_len - self.raw_buf.capacity());
        }
        for p in pixels {
            self.raw_buf.push(p.0);
            self.raw_buf.push(p.1);
            self.raw_buf.push(p.2);
            self.raw_buf.push(p.3);
        }
        let hash = fnv1a_bytes(&self.raw_buf) ^ if is_sleep { 1 } else { 0 };
        let packet = self.compress_prepared_raw(width, height, is_sleep)?;
        Some((hash, packet))
    }

    fn prepare_raw(&mut self, pixels: &[Rgba], is_sleep: bool) -> u64 {
        let raw_len = pixels.len() * 4;
        self.raw_buf.clear();
        if self.raw_buf.capacity() < raw_len {
            self.raw_buf.reserve(raw_len - self.raw_buf.capacity());
        }
        for p in pixels {
            self.raw_buf.push(p.0);
            self.raw_buf.push(p.1);
            self.raw_buf.push(p.2);
            self.raw_buf.push(p.3);
        }
        fnv1a_bytes(&self.raw_buf) ^ if is_sleep { 1 } else { 0 }
    }

    fn compress_prepared_raw(&mut self, width: u16, height: u16, is_sleep: bool) -> Option<Vec<u8>> {
        self.zlib.reset();
        self.z_buf.clear();
        if self.z_buf.capacity() < 8192 {
            self.z_buf.reserve(8192 - self.z_buf.capacity());
        }

        let mut in_pos = 0usize;
        loop {
            if self.z_buf.len() == self.z_buf.capacity() {
                let grow = self.z_buf.capacity().max(4096);
                self.z_buf.reserve(grow);
            }
            let before_in = self.zlib.total_in() as usize;
            match self.zlib.compress_vec(
                &self.raw_buf[in_pos..],
                &mut self.z_buf,
                FlushCompress::Finish,
            ) {
                Ok(Status::StreamEnd) => break,
                Ok(Status::Ok) | Ok(Status::BufError) => {
                    let consumed = (self.zlib.total_in() as usize).saturating_sub(before_in);
                    in_pos = (in_pos + consumed).min(self.raw_buf.len());
                    if self.z_buf.len() == self.z_buf.capacity() || consumed == 0 {
                        let grow = self.z_buf.capacity().max(4096);
                        self.z_buf.reserve(grow);
                    }
                }
                Err(_) => return None,
            }
        }

        let mut packet = Vec::with_capacity(8 + self.z_buf.len());
        packet.push(FRAME_MAGIC);
        packet.push(if is_sleep { FRAME_FLAG_SLEEP } else { 0 });
        packet.extend_from_slice(&width.to_le_bytes());
        packet.extend_from_slice(&height.to_le_bytes());
        packet.extend_from_slice(&0u16.to_le_bytes());
        packet.extend_from_slice(&self.z_buf);
        Some(packet)
    }
}

#[derive(Clone)]
pub struct RemoteServerHandle {
    shared: Arc<Mutex<SharedState>>,
    outbox: Arc<Mutex<Outbox>>,
    compressor: Arc<Mutex<Option<FrameCompressor>>>,
    connected: Arc<AtomicBool>,
    active_session_id: Arc<AtomicU64>,
    next_session_id: Arc<AtomicU64>,
    active_client_handlers: Arc<AtomicUsize>,
    bus: EventBus,
}

struct ClientSlotGuard {
    counter: Arc<AtomicUsize>,
}

impl ClientSlotGuard {
    fn try_acquire(counter: &Arc<AtomicUsize>, max: usize) -> Option<Self> {
        let mut current = counter.load(Ordering::Acquire);
        loop {
            if current >= max {
                return None;
            }
            match counter.compare_exchange_weak(
                current,
                current + 1,
                Ordering::AcqRel,
                Ordering::Acquire,
            ) {
                Ok(_) => {
                    return Some(Self {
                        counter: Arc::clone(counter),
                    })
                }
                Err(actual) => current = actual,
            }
        }
    }
}

impl Drop for ClientSlotGuard {
    fn drop(&mut self) {
        self.counter.fetch_sub(1, Ordering::AcqRel);
    }
}

struct PrefixedStream {
    prefix: Cursor<Vec<u8>>,
    inner: TcpStream,
}

impl PrefixedStream {
    fn new(prefix: Vec<u8>, inner: TcpStream) -> Self {
        Self {
            prefix: Cursor::new(prefix),
            inner,
        }
    }

    fn inner_ref(&self) -> &TcpStream {
        &self.inner
    }
}

impl Read for PrefixedStream {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        let pos = self.prefix.position() as usize;
        let len = self.prefix.get_ref().len();
        if pos < len {
            let n = self.prefix.read(buf)?;
            if (self.prefix.position() as usize) >= self.prefix.get_ref().len() {
                // Free the buffered HTTP upgrade header once fully consumed.
                self.prefix = Cursor::new(Vec::new());
            }
            Ok(n)
        } else {
            self.inner.read(buf)
        }
    }
}

impl Write for PrefixedStream {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        self.inner.write(buf)
    }

    fn flush(&mut self) -> std::io::Result<()> {
        self.inner.flush()
    }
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
    SetVolume {
        level: u8,
    },
    ToggleMute,
}

fn splitmix64(state: &mut u64) -> u64 {
    *state = state.wrapping_add(0x9e3779b97f4a7c15);
    let mut z = *state;
    z = (z ^ (z >> 30)).wrapping_mul(0xbf58476d1ce4e5b9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94d049bb133111eb);
    z ^ (z >> 31)
}

fn hash_random_state<T: Hash>(value: &T) -> u64 {
    let state = RandomState::new();
    
    
    state.hash_one(value)
}

fn rand_seed() -> u64 {
    let ctr = RNG_COUNTER.fetch_add(1, Ordering::Relaxed);
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| {
            let n = d.as_nanos();
            (n as u64) ^ ((n >> 64) as u64).rotate_left(13)
        })
        .unwrap_or(0x1234_5678_9abc_def0);
    let now = Instant::now();
    let pid = std::process::id() as u64;
    let stack_var = 0u64;
    let addr = (&stack_var as *const u64) as u64;

    let h1 = hash_random_state(&(ctr, nanos, pid));
    let h2 = hash_random_state(&(now, addr, h1));
    let h3 = hash_random_state(&(h2, ctr.wrapping_mul(0x9e3779b97f4a7c15)));

    h1 ^ h2.rotate_left(21)
        ^ h3.rotate_left(43)
        ^ nanos
        ^ pid.rotate_left(17)
        ^ addr.rotate_left(29)
}

fn ct_eq(a: &[u8], b: &[u8]) -> bool {
    if a.len() != b.len() {
        return false;
    }
    let mut diff = 0u8;
    for (&x, &y) in a.iter().zip(b.iter()) {
        diff |= x ^ y;
    }
    diff == 0
}

fn fill_os_random(buf: &mut [u8]) -> bool {
    #[cfg(windows)]
    {
        const BCRYPT_USE_SYSTEM_PREFERRED_RNG: u32 = 0x0000_0002;
        #[link(name = "bcrypt")]
        extern "system" {
            fn BCryptGenRandom(
                h_algorithm: *mut std::ffi::c_void,
                pb_buffer: *mut u8,
                cb_buffer: u32,
                dw_flags: u32,
            ) -> i32;
        }
        let Ok(len) = u32::try_from(buf.len()) else {
            return false;
        };
        // SAFETY: `buf` is a valid mutable byte slice of length `len`; passing a null
        // algorithm handle with `BCRYPT_USE_SYSTEM_PREFERRED_RNG` fills it from OS CSPRNG.
        let status = unsafe {
            BCryptGenRandom(
                std::ptr::null_mut(),
                buf.as_mut_ptr(),
                len,
                BCRYPT_USE_SYSTEM_PREFERRED_RNG,
            )
        };
        status == 0
    }
    #[cfg(not(windows))]
    {
        if let Ok(mut f) = std::fs::File::open("/dev/urandom") {
            return f.read_exact(buf).is_ok();
        }
        false
    }
}

fn fill_random_bytes(buf: &mut [u8]) {
    if fill_os_random(buf) {
        return;
    }
    let mut st = rand_seed();
    for chunk in buf.chunks_mut(8) {
        let val = (splitmix64(&mut st) ^ hash_random_state(&st)).to_le_bytes();
        chunk.copy_from_slice(&val[..chunk.len()]);
    }
}

pub fn generate_token() -> String {
    use std::fmt::Write as _;
    let mut bytes = [0u8; 16];
    fill_random_bytes(&mut bytes);
    let mut out = String::with_capacity(32);
    for b in bytes {
        let _ = write!(&mut out, "{b:02x}");
    }
    out
}

pub fn generate_pin() -> String {
    const BOUND: u32 = 1_000_000;
    const LIMIT: u32 = u32::MAX - (u32::MAX % BOUND);
    let mut buf = [0u8; 4];
    loop {
        fill_random_bytes(&mut buf);
        let v = u32::from_le_bytes(buf);
        if v < LIMIT {
            return format!("{:06}", v % BOUND);
        }
    }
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
    #[cfg(target_os = "macos")]
    {
        crate::macos::string(5)
    }
    #[cfg(windows)]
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
    let [a, b, _c, d] = ip.octets();
    let is_virtual_host_one = d == 1;
    // Prefer real home/office LAN ranges; deprioritize virtual `.1` host-only/bridge adapters
    if a == 192 && b == 168 {
        return if is_virtual_host_one { 3 } else { 0 };
    }
    if a == 10 {
        return if is_virtual_host_one { 4 } else { 1 };
    }
    // 172.16.0.0/12 is commonly WSL2 / Hyper-V / Docker / VPN virtual switches
    if a == 172 && (16..=31).contains(&b) {
        return if is_virtual_host_one { 5 } else { 2 };
    }
    6
}

fn select_best_lan_ipv4(ips: &[String]) -> Option<Ipv4Addr> {
    ips.iter()
        .filter_map(|s| s.parse::<Ipv4Addr>().ok())
        .filter(|ip| {
            !ip.is_loopback()
                && !ip.is_unspecified()
                && !ip.is_link_local()
                && !ip.is_multicast()
                && !ip.is_broadcast()
        })
        .min_by_key(|&ip| ip_lan_priority(ip))
}

fn list_local_ipv4s_uncached() -> Vec<String> {
    #[cfg(windows)]
    use windows::Win32::NetworkManagement::IpHelper::{GetIpAddrTable, MIB_IPADDRTABLE};

    let mut ips: Vec<Ipv4Addr> = Vec::new();
    let primary = primary_outbound_ipv4();
    if let Some(p) = primary {
        ips.push(p);
    }

    #[cfg(target_os = "macos")]
    for ip in crate::macos::local_ips() {
        if ip.is_private() && !ips.contains(&ip) {
            ips.push(ip);
        }
    }
    #[cfg(windows)]
    unsafe {
        let mut size: u32 = 0;
        let _ = GetIpAddrTable(None, &mut size, false);
        let alloc_bytes = size as usize;
        if alloc_bytes >= std::mem::size_of::<u32>() {
            let mut aligned = vec![0u32; alloc_bytes.div_ceil(4)];
            let ptr = aligned.as_mut_ptr() as *mut MIB_IPADDRTABLE;
            let mut out_size = size;
            if GetIpAddrTable(Some(ptr), &mut out_size, false) == 0 {
                let byte_len =
                    (out_size as usize).min(aligned.len() * std::mem::size_of::<u32>());
                let count = (*ptr).dwNumEntries as usize;
                let base = std::ptr::addr_of!((*ptr).table)
                    as *const windows::Win32::NetworkManagement::IpHelper::MIB_IPADDRROW_XP;
                let offset_of_table =
                    (base as usize).saturating_sub(aligned.as_ptr() as usize);
                let row_size = std::mem::size_of::<
                    windows::Win32::NetworkManagement::IpHelper::MIB_IPADDRROW_XP,
                >();
                if let Some(needed) = count
                    .checked_mul(row_size)
                    .and_then(|n| offset_of_table.checked_add(n))
                {
                    if needed <= byte_len {
                        let rows = std::slice::from_raw_parts(base, count);
                        for row in rows {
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
        }
    }

    // Sort so real LAN (192.168.x.x) always comes before VPN/WSL/Hyper-V (172.16-31.x.x)
    ips.sort_by_key(|&ip| (ip_lan_priority(ip), if Some(ip) == primary { 0u8 } else { 1u8 }));

    if ips.is_empty() {
        ips.push(Ipv4Addr::LOCALHOST);
    }
    ips.into_iter().map(|ip| ip.to_string()).collect()
}

pub fn list_local_ipv4s() -> Vec<String> {
    let cache = LOCAL_IP_CACHE.get_or_init(|| Mutex::new(None));
    {
        let guard = lock_unpoison(cache);
        if let Some((fetched_at, ref ips)) = *guard {
            if fetched_at.elapsed() < LOCAL_IP_CACHE_TTL {
                return ips.clone();
            }
        }
    }

    let fresh = list_local_ipv4s_uncached();
    let mut guard = lock_unpoison(cache);
    *guard = Some((Instant::now(), fresh.clone()));
    fresh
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

fn format_ios_pwa_qr_url(ips: &[String], port: u16, pin: &str) -> Option<String> {
    let primary_ip = select_best_lan_ipv4(ips)?;
    Some(format!("http://{primary_ip}:{port}/?pin={pin}"))
}

impl RemoteServerHandle {
    fn new(bus: EventBus, enabled: bool, port: u16, token: String, skin_name: String) -> Self {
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
            ios_pwa_enabled: false,
            active_client_is_pwa: false,
            running: false,
            tcp_worker_active: false,
            udp_worker_active: false,
            port: effective_port,
            pin,
            token: effective_token,
            failed_pin_attempts: 0,
            pin_locked_until: None,
            pin_failures_by_ip: HashMap::new(),
            pc_name,
            skin_name,
            connected_device: None,
            last_error: None,
        }));
        let outbox = Arc::new(Mutex::new(Outbox::new()));
        let compressor = Arc::new(Mutex::new(None));
        let connected = Arc::new(AtomicBool::new(false));
        let active_session_id = Arc::new(AtomicU64::new(0));
        let next_session_id = Arc::new(AtomicU64::new(1));
        let active_client_handlers = Arc::new(AtomicUsize::new(0));

        Self {
            shared,
            outbox,
            compressor,
            connected,
            active_session_id,
            next_session_id,
            active_client_handlers,
            bus,
        }
    }

    pub fn start(
        bus: EventBus,
        enabled: bool,
        port: u16,
        token: String,
        skin_name: String,
    ) -> Self {
        let handle = Self::new(bus, enabled, port, token, skin_name);
        handle.ensure_workers();
        handle
    }

    fn ensure_workers(&self) {
        let (spawn_tcp, spawn_udp) = {
            let mut st = lock_unpoison(&self.shared);
            let need_tcp = st.any_enabled();
            let need_udp = st.enabled;
            let spawn_tcp = if need_tcp && !st.tcp_worker_active {
                st.tcp_worker_active = true;
                true
            } else {
                false
            };
            let spawn_udp = if need_udp && !st.udp_worker_active {
                st.udp_worker_active = true;
                true
            } else {
                false
            };
            (spawn_tcp, spawn_udp)
        };

        if spawn_tcp {
            let ws_handle = self.clone();
            if std::thread::Builder::new()
                .name("pixel-pal-remote-ws".to_string())
                .stack_size(WORKER_STACK_SIZE)
                .spawn(move || run_ws_listener(ws_handle))
                .is_err()
            {
                let mut st = lock_unpoison(&self.shared);
                st.tcp_worker_active = false;
            }
        }

        if spawn_udp {
            let udp_handle = self.clone();
            if std::thread::Builder::new()
                .name("pixel-pal-remote-udp".to_string())
                .stack_size(WORKER_STACK_SIZE)
                .spawn(move || run_udp_discovery(udp_handle))
                .is_err()
            {
                let mut st = lock_unpoison(&self.shared);
                st.udp_worker_active = false;
            }
        }
    }

    pub fn is_connected(&self) -> bool {
        self.connected.load(Ordering::Acquire)
    }

    #[allow(dead_code)]
    pub fn is_enabled(&self) -> bool {
        lock_unpoison(&self.shared).enabled
    }

    pub fn set_enabled(&self, enabled: bool) {
        let (changed, both_disabled) = {
            let mut st = lock_unpoison(&self.shared);
            let changed = st.enabled != enabled;
            st.enabled = enabled;
            (changed, !st.any_enabled())
        };
        if both_disabled {
            *lock_unpoison(&self.compressor) = None;
        }
        self.ensure_workers();
        if changed {
            crate::win_monitor::trim_process_memory();
        }
    }

    #[allow(dead_code)]
    pub fn set_ios_pwa_enabled(&self, enabled: bool) {
        let (changed, both_disabled) = {
            let mut st = lock_unpoison(&self.shared);
            let changed = st.ios_pwa_enabled != enabled;
            st.ios_pwa_enabled = enabled;
            (changed, !st.any_enabled())
        };
        if both_disabled {
            *lock_unpoison(&self.compressor) = None;
        }
        self.ensure_workers();
        if changed {
            crate::win_monitor::trim_process_memory();
        }
    }

    #[allow(dead_code)]
    pub fn ios_pwa_enabled(&self) -> bool {
        lock_unpoison(&self.shared).ios_pwa_enabled
    }

    #[allow(dead_code)]
    pub fn ios_pwa_qr_url(&self) -> Option<String> {
        let ips = list_local_ipv4s();
        let (port, pin) = {
            let st = lock_unpoison(&self.shared);
            (st.port, st.pin.clone())
        };
        format_ios_pwa_qr_url(&ips, port, &pin)
    }

    pub fn set_skin_name(&self, name: String) {
        lock_unpoison(&self.shared).skin_name = name;
    }

    pub fn regenerate_pin(&self) -> String {
        let pin = generate_pin();
        let mut st = lock_unpoison(&self.shared);
        st.pin = pin.clone();
        st.clear_pin_lockout();
        pin
    }

    pub fn unpair_and_reset(&self) -> (String, String) {
        let token = generate_token();
        let pin = generate_pin();
        let mut st = lock_unpoison(&self.shared);
        st.token = token.clone();
        st.pin = pin.clone();
        st.clear_pin_lockout();
        let mut ob = lock_unpoison(&self.outbox);
        ob.kick_active = true;
        ob.pending_sounds.clear();
        (token, pin)
    }

    pub fn status(&self) -> RemoteStatus {
        let ips = list_local_ipv4s();
        let st = lock_unpoison(&self.shared);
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

        // Rate-limit check before touching pixel buffer
        {
            let ob = lock_unpoison(&self.outbox);
            if ob
                .last_frame_at
                .is_some_and(|t| now.duration_since(t) < Duration::from_millis(36))
            {
                return;
            }
        }

        // Reuse persistent raw_buf + Compress state (zero ~494KB/frame heap churn at 27 FPS)
        let mut comp_guard = lock_unpoison(&self.compressor);
        let comp = comp_guard.get_or_insert_with(FrameCompressor::new);
        let hash = comp.prepare_raw(pixels, is_sleep);

        {
            let ob = lock_unpoison(&self.outbox);
            if ob.last_frame_hash == hash {
                return;
            }
        }

        let Some(packet) = comp.compress_prepared_raw(width, height, is_sleep) else {
            return;
        };
        drop(comp_guard);

        let packet: Arc<[u8]> = Arc::from(packet);
        let mut ob = lock_unpoison(&self.outbox);
        ob.last_frame_hash = hash;
        ob.last_frame_at = Some(now);
        ob.cached_frame = Some(Arc::clone(&packet));
        ob.pending_frame = Some(packet);
    }

    pub fn push_state_json(&self, json: String, force: bool) {
        let hash = fnv1a_bytes(json.as_bytes());
        let mut ob = lock_unpoison(&self.outbox);
        if !force && ob.last_state_hash == hash {
            return;
        }
        ob.last_state_hash = hash;
        let shared: Arc<str> = Arc::from(json);
        ob.cached_state = Some(Arc::clone(&shared));
        if self.is_connected() {
            ob.pending_state = Some(shared);
        }
    }

    pub fn push_hub_json(&self, json: String) {
        let hash = fnv1a_bytes(json.as_bytes());
        let mut ob = lock_unpoison(&self.outbox);
        if ob.last_hub_hash == hash && ob.cached_hub.as_deref() == Some(json.as_str()) {
            return;
        }
        ob.last_hub_hash = hash;
        let shared: Arc<str> = Arc::from(json);
        ob.cached_hub = Some(Arc::clone(&shared));
        if self.is_connected() {
            ob.pending_hub = Some(shared);
        }
    }

    pub fn push_sound(&self, kind: SoundKind, volume: u32) {
        if !self.is_connected() {
            return;
        }
        let kind_str = match kind {
            SoundKind::Click => "click",
            SoundKind::Notify => "notify",
            SoundKind::Reminder => "reminder",
            SoundKind::BreakSoft => "break_soft",
            SoundKind::BreakEscalated => "break_escalated",
            SoundKind::BounceSoft | SoundKind::SlimePeel => "bounce_soft",
            SoundKind::BounceHard | SoundKind::SlimeStick => "bounce_hard",
        };
        let msg = format!("{{\"type\":\"sound\",\"kind\":\"{kind_str}\",\"volume\":{volume}}}");
        let mut ob = lock_unpoison(&self.outbox);
        if ob.pending_sounds.len() < 8 {
            ob.pending_sounds.push_back(msg);
        }
    }
}

fn run_ws_listener(handle: RemoteServerHandle) {
    loop {
        let port = {
            let mut st = lock_unpoison(&handle.shared);
            if !st.any_enabled() {
                st.running = false;
                st.tcp_worker_active = false;
                return;
            }
            st.port
        };

        let bind_addr = format!("0.0.0.0:{port}");
        let listener = match TcpListener::bind(&bind_addr) {
            Ok(l) => {
                let _ = l.set_nonblocking(true);
                {
                    let mut st = lock_unpoison(&handle.shared);
                    st.running = true;
                    st.last_error = None;
                }
                crate::win_monitor::trim_process_memory();
                l
            }
            Err(err) => {
                {
                    let mut st = lock_unpoison(&handle.shared);
                    st.running = false;
                    st.last_error = Some(err.to_string());
                }
                for _ in 0..20 {
                    if !lock_unpoison(&handle.shared).any_enabled() {
                        break;
                    }
                    std::thread::sleep(Duration::from_millis(100));
                }
                continue;
            }
        };

        loop {
            if !lock_unpoison(&handle.shared).any_enabled() {
                break;
            }
            match listener.accept() {
                Ok((stream, _peer)) => {
                    let Some(slot_guard) = ClientSlotGuard::try_acquire(
                        &handle.active_client_handlers,
                        MAX_CONCURRENT_CLIENTS,
                    ) else {
                        drop(stream);
                        continue;
                    };
                    let h = handle.clone();
                    let _ = std::thread::Builder::new()
                        .name("pixel-pal-ws-client".to_string())
                        .stack_size(CLIENT_STACK_SIZE)
                        .spawn(move || {
                            let _guard = slot_guard;
                            handle_tcp_client(h, stream);
                        });
                }
                Err(ref e) if e.kind() == ErrorKind::WouldBlock => {
                    std::thread::sleep(Duration::from_millis(40));
                }
                Err(_) => {
                    std::thread::sleep(Duration::from_millis(100));
                }
            }
        }
        // `listener` is dropped here before re-checking `any_enabled()` and clearing `tcp_worker_active`.
    }
}

fn find_header_end(buf: &[u8]) -> Option<usize> {
    buf.windows(4).position(|w| w == b"\r\n\r\n")
}

fn is_websocket_upgrade_headers(header_text: &str) -> bool {
    for line in header_text.split("\r\n").skip(1) {
        if let Some((name, value)) = line.split_once(':') {
            if name.trim().eq_ignore_ascii_case("upgrade")
                && value
                    .split(',')
                    .any(|tok| tok.trim().eq_ignore_ascii_case("websocket"))
            {
                return true;
            }
        }
    }
    false
}

fn write_http_response(
    stream: &mut TcpStream,
    status: &str,
    content_type: Option<&str>,
    cache_control: Option<&str>,
    extra_headers: &[(&str, &str)],
    body: &[u8],
    send_body: bool,
    keep_alive: bool,
) -> bool {
    let mut resp = format!("HTTP/1.1 {status}\r\n");
    if let Some(ct) = content_type {
        resp.push_str(&format!("Content-Type: {ct}\r\n"));
    }
    if let Some(cc) = cache_control {
        resp.push_str(&format!("Cache-Control: {cc}\r\n"));
    }
    for (k, v) in extra_headers {
        resp.push_str(&format!("{k}: {v}\r\n"));
    }
    if keep_alive {
        resp.push_str(&format!(
            "Content-Length: {}\r\nConnection: keep-alive\r\nKeep-Alive: timeout=3, max=12\r\n\r\n",
            body.len()
        ));
    } else {
        resp.push_str(&format!(
            "Content-Length: {}\r\nConnection: close\r\n\r\n",
            body.len()
        ));
    }

    let ok = stream.write_all(resp.as_bytes()).is_ok()
        && (!send_body || body.is_empty() || stream.write_all(body).is_ok())
        && stream.flush().is_ok();
    ok
}

fn client_wants_keep_alive(header_text: &str) -> bool {
    let request_line = header_text.split("\r\n").next().unwrap_or("");
    let is_http_10 = request_line.ends_with("HTTP/1.0");
    let mut saw_close = false;
    let mut saw_keep_alive = false;
    for line in header_text.split("\r\n").skip(1) {
        if let Some((name, val)) = line.split_once(':') {
            if name.trim().eq_ignore_ascii_case("connection") {
                for tok in val.split(',') {
                    let t = tok.trim();
                    if t.eq_ignore_ascii_case("close") {
                        saw_close = true;
                    } else if t.eq_ignore_ascii_case("keep-alive") {
                        saw_keep_alive = true;
                    }
                }
            }
        }
    }
    if saw_close {
        false
    } else if is_http_10 {
        saw_keep_alive
    } else {
        true
    }
}

fn handle_http_request(
    handle: &RemoteServerHandle,
    stream: &mut TcpStream,
    header_text: &str,
    keep_alive: bool,
) -> bool {
    let ios_enabled = lock_unpoison(&handle.shared).ios_pwa_enabled;
    if !ios_enabled {
        let _ = write_http_response(stream, "403 Forbidden", None, None, &[], b"", false, false);
        return false;
    }

    let request_line = header_text.split("\r\n").next().unwrap_or("");
    let mut parts = request_line.split_ascii_whitespace();
    let method = parts.next().unwrap_or("");
    let target = parts.next().unwrap_or("");

    let send_body = match method {
        "GET" => true,
        "HEAD" => false,
        _ => {
            let _ = write_http_response(
                stream,
                "405 Method Not Allowed",
                None,
                None,
                &[("Allow", "GET, HEAD")],
                b"",
                false,
                false,
            );
            return false;
        }
    };

    let path = target
        .split('?')
        .next()
        .unwrap_or(target)
        .split('#')
        .next()
        .unwrap_or(target);

    let wrote = match path {
        "/" | "/index.html" => write_http_response(
            stream,
            "200 OK",
            Some("text/html; charset=utf-8"),
            Some("no-store"),
            &[("X-Content-Type-Options", "nosniff")],
            ios_pwa::INDEX_HTML.as_bytes(),
            send_body,
            keep_alive,
        ),
        "/manifest.webmanifest" | "/manifest.json" => write_http_response(
            stream,
            "200 OK",
            Some("application/manifest+json; charset=utf-8"),
            Some("no-cache"),
            &[("X-Content-Type-Options", "nosniff")],
            ios_pwa::MANIFEST_JSON.as_bytes(),
            send_body,
            keep_alive,
        ),
        "/icon-180.png"
        | "/apple-touch-icon.png"
        | "/apple-touch-icon-precomposed.png"
        | "/favicon.ico" => write_http_response(
            stream,
            "200 OK",
            Some("image/png"),
            Some("public, max-age=86400"),
            &[("X-Content-Type-Options", "nosniff")],
            ios_pwa::icon_180_png(),
            send_body,
            keep_alive,
        ),
        "/icon-512.png" => write_http_response(
            stream,
            "200 OK",
            Some("image/png"),
            Some("public, max-age=86400"),
            &[("X-Content-Type-Options", "nosniff")],
            ios_pwa::icon_512_png(),
            send_body,
            keep_alive,
        ),
        _ => write_http_response(
            stream,
            "404 Not Found",
            Some("text/plain; charset=utf-8"),
            Some("no-store"),
            &[],
            b"Not Found",
            send_body,
            keep_alive,
        ),
    };
    wrote && keep_alive
}

fn format_socket_host(addr: SocketAddr, port: u16) -> String {
    match addr.ip() {
        IpAddr::V4(v4) => format!("{v4}:{port}"),
        IpAddr::V6(v6) => format!("[{v6}]:{port}"),
    }
}

fn is_allowed_local_host(host_hdr: &str, listen_port: u16) -> bool {
    let host = host_hdr.trim();
    if host.is_empty() {
        return false;
    }
    let localhost_v4 = format!("127.0.0.1:{listen_port}");
    let localhost_name = format!("localhost:{listen_port}");
    let localhost_v6 = format!("[::1]:{listen_port}");
    if host.eq_ignore_ascii_case(&localhost_v4)
        || host.eq_ignore_ascii_case(&localhost_name)
        || host.eq_ignore_ascii_case(&localhost_v6)
    {
        return true;
    }
    for ip in list_local_ipv4s() {
        let candidate = format!("{ip}:{listen_port}");
        if host.eq_ignore_ascii_case(&candidate) {
            return true;
        }
    }
    false
}

fn is_allowed_local_host_with_addr(
    host_hdr: &str,
    local_addr: Option<SocketAddr>,
    listen_port: u16,
) -> bool {
    let host = host_hdr.trim();
    if host.is_empty() {
        return false;
    }
    if is_allowed_local_host(host, listen_port) {
        return true;
    }
    if let Some(addr) = local_addr {
        let expected = format_socket_host(addr, listen_port);
        if host.eq_ignore_ascii_case(&expected) {
            return true;
        }
    }
    false
}

/// Validates HTTP/WebSocket `Host` and optional `Origin` headers against local addresses.
/// Returns `Ok(true)` if a valid local browser `Origin` was present, `Ok(false)` if `Origin`
/// was absent (non-browser native client), or `Err(())` if `Host` or `Origin` is disallowed.
fn validate_request_host_and_origin(
    raw_headers: &str,
    local_addr: Option<SocketAddr>,
    listen_port: u16,
) -> Result<bool, ()> {
    let mut host_hdr: Option<&str> = None;
    let mut origin_hdr: Option<&str> = None;

    for line in raw_headers.split("\r\n").skip(1) {
        if let Some((name, value)) = line.split_once(':') {
            let key = name.trim();
            if key.eq_ignore_ascii_case("host") {
                if host_hdr.is_some() {
                    return Err(());
                }
                host_hdr = Some(value.trim());
            } else if key.eq_ignore_ascii_case("origin") {
                if origin_hdr.is_some() {
                    return Err(());
                }
                origin_hdr = Some(value.trim());
            }
        }
    }

    let Some(host) = host_hdr else {
        return Err(());
    };
    if !is_allowed_local_host_with_addr(host, local_addr, listen_port) {
        return Err(());
    }

    let Some(orig) = origin_hdr else {
        return Ok(false);
    };

    let trimmed = orig.trim().trim_end_matches('/');
    if trimmed.is_empty() || trimmed.eq_ignore_ascii_case("null") {
        return Err(());
    }
    let Some(scheme) = trimmed.as_bytes().get(..7) else {
        return Err(());
    };
    if !scheme.eq_ignore_ascii_case(b"http://") {
        return Err(());
    }
    let Some(origin_host) = trimmed.get(7..).filter(|s| !s.is_empty()) else {
        return Err(());
    };
    if !is_allowed_local_host_with_addr(origin_host, local_addr, listen_port) {
        return Err(());
    }
    Ok(true)
}

fn handle_tcp_client(handle: RemoteServerHandle, mut stream: TcpStream) {
    // On Windows (Winsock2), accepted sockets inherit non-blocking mode from the listener!
    // Switch back to blocking mode so HTTP parsing, tungstenite accept, and timed reads work reliably.
    let _ = stream.set_nonblocking(false);
    let _ = stream.set_nodelay(true);
    let _ = stream.set_write_timeout(Some(Duration::from_secs(3)));

    let local_addr = stream.local_addr().ok();
    let listen_port = local_addr
        .map(|a| a.port())
        .unwrap_or_else(|| lock_unpoison(&handle.shared).port);

    const MAX_KEEPALIVE_REQUESTS: usize = 12;
    const INITIAL_HEADER_DEADLINE: Duration = Duration::from_secs(5);
    const KEEPALIVE_IDLE_DEADLINE: Duration = Duration::from_secs(3);

    let mut buf = Vec::with_capacity(1024);
    let mut tmp = [0u8; 1024];

    for req_idx in 0..MAX_KEEPALIVE_REQUESTS {
        let deadline = Instant::now()
            + if req_idx == 0 {
                INITIAL_HEADER_DEADLINE
            } else {
                KEEPALIVE_IDLE_DEADLINE
            };
        let mut header_end = find_header_end(&buf);
        while header_end.is_none() && buf.len() < MAX_HTTP_HEADER_BYTES {
            let remaining = deadline.saturating_duration_since(Instant::now());
            if remaining.is_zero() {
                return;
            }
            let _ = stream.set_read_timeout(Some(remaining.min(Duration::from_secs(2))));
            let max_read = (MAX_HTTP_HEADER_BYTES - buf.len()).min(tmp.len());
            match stream.read(&mut tmp[..max_read]) {
                Ok(0) => return,
                Ok(n) => {
                    buf.extend_from_slice(&tmp[..n]);
                    header_end = find_header_end(&buf);
                }
                Err(ref e) if e.kind() == ErrorKind::Interrupted => continue,
                Err(ref e)
                    if e.kind() == ErrorKind::WouldBlock || e.kind() == ErrorKind::TimedOut =>
                {
                    if Instant::now() >= deadline {
                        return;
                    }
                    continue;
                }
                Err(_) => return,
            }
        }

        let Some(end) = header_end else {
            if buf.len() >= MAX_HTTP_HEADER_BYTES {
                let _ = write_http_response(
                    &mut stream,
                    "431 Request Header Fields Too Large",
                    None,
                    None,
                    &[],
                    b"",
                    false,
                    false,
                );
            }
            return;
        };

        let header_text = String::from_utf8_lossy(&buf[..end]).into_owned();
        let Ok(is_browser_origin) =
            validate_request_host_and_origin(&header_text, local_addr, listen_port)
        else {
            let _ = write_http_response(
                &mut stream,
                "403 Forbidden",
                None,
                None,
                &[],
                b"",
                false,
                false,
            );
            return;
        };

        if is_websocket_upgrade_headers(&header_text) {
            let allowed = {
                let st = lock_unpoison(&handle.shared);
                st.any_enabled() && (!is_browser_origin || st.ios_pwa_enabled)
            };
            if !allowed {
                let _ = write_http_response(
                    &mut stream,
                    "403 Forbidden",
                    None,
                    None,
                    &[],
                    b"",
                    false,
                    false,
                );
                return;
            }
            handle_ws_stream(handle, PrefixedStream::new(buf, stream), is_browser_origin);
            return;
        }

        buf.drain(..end + 4);
        let active_clients = handle.active_client_handlers.load(Ordering::Acquire);
        let allow_keep_alive = req_idx + 1 < MAX_KEEPALIVE_REQUESTS
            && active_clients < MAX_CONCURRENT_CLIENTS.saturating_sub(2)
            && client_wants_keep_alive(&header_text);
        if !handle_http_request(&handle, &mut stream, &header_text, allow_keep_alive) {
            return;
        }
    }
}

#[cfg(test)]
fn handle_ws_client(handle: RemoteServerHandle, stream: TcpStream) {
    handle_tcp_client(handle, stream);
}

fn handle_ws_stream(handle: RemoteServerHandle, stream: PrefixedStream, is_browser_origin: bool) {
    let peer_ip = stream.inner_ref().peer_addr().ok().map(|a| a.ip());
    let _ = stream
        .inner_ref()
        .set_read_timeout(Some(Duration::from_secs(5)));
    let _ = stream
        .inner_ref()
        .set_write_timeout(Some(Duration::from_secs(2)));

    let ws_cfg = WebSocketConfig {
        max_message_size: Some(MAX_WS_INCOMING_BYTES),
        max_frame_size: Some(MAX_WS_INCOMING_BYTES),
        ..Default::default()
    };
    let Ok(mut ws) = accept_with_config(stream, Some(ws_cfg)) else {
        return;
    };

    // Wait for initial pair or auth message within 5s, tolerating pre-auth Ping/Pong frames
    let auth_deadline = Instant::now() + Duration::from_secs(5);
    let first_msg = loop {
        let Some(remaining) = auth_deadline.checked_duration_since(Instant::now()) else {
            return;
        };
        if remaining.is_zero() {
            return;
        }
        let _ = ws.get_ref().inner_ref().set_read_timeout(Some(remaining));
        match ws.read() {
            Ok(Message::Text(txt)) => break txt,
            Ok(Message::Ping(p)) => {
                if ws.send(Message::Pong(p)).is_err() {
                    return;
                }
            }
            Ok(Message::Pong(_)) => {}
            _ => return,
        }
    };

    let Ok(parsed) = serde_json::from_str::<ClientMsg>(&first_msg) else {
        let _ = ws.send(Message::Text(
            r#"{"type":"auth_err","reason":"bad_request"}"#.to_string(),
        ));
        let _ = ws.close(None);
        return;
    };

    enum AuthDecision {
        Accepted {
            my_id: u64,
            device_name: String,
            token: String,
            pc_name: String,
            replaced_existing: bool,
        },
        Rejected {
            reason: &'static str,
            close_disabled: bool,
            pin_rotated: bool,
        },
    }

    // Perform mode check, credential check, rate limiting, outbox reset, and active-client
    // registration atomically under `shared` (then `outbox`) to eliminate auth/unpair TOCTOU.
    let decision = {
        let mut st = lock_unpoison(&handle.shared);
        let is_pwa = is_browser_origin;
        let mode_allowed = if is_pwa {
            st.ios_pwa_enabled
        } else {
            st.enabled
        };

        if !mode_allowed {
            AuthDecision::Rejected {
                reason: "disabled",
                close_disabled: true,
                pin_rotated: false,
            }
        } else {
            let auth_res: Result<String, (&'static str, bool)> = match parsed {
                ClientMsg::Pair { pin, device_name } => {
                    let now = Instant::now();
                    if st.is_pin_locked(peer_ip, now) {
                        Err(("locked", false))
                    } else {
                        let clean_pin: String =
                            pin.chars().filter(|c| c.is_ascii_digit()).collect();
                        if ct_eq(clean_pin.as_bytes(), st.pin.as_bytes()) {
                            st.failed_pin_attempts = 0;
                            st.pin_locked_until = None;
                            if let Some(ip) = peer_ip {
                                st.pin_failures_by_ip.remove(&ip);
                            }
                            let name = if device_name.trim().is_empty() {
                                DEFAULT_DEVICE_NAME.to_string()
                            } else {
                                device_name.trim().chars().take(48).collect()
                            };
                            Ok(name)
                        } else {
                            let rotated = st.record_pin_failure(peer_ip, now);
                            Err(("invalid_credentials", rotated))
                        }
                    }
                }
                ClientMsg::Auth {
                    token: t,
                    device_name,
                } => {
                    if ct_eq(t.as_bytes(), st.token.as_bytes()) {
                        let name = if device_name.trim().is_empty() {
                            DEFAULT_DEVICE_NAME.to_string()
                        } else {
                            device_name.trim().chars().take(48).collect()
                        };
                        Ok(name)
                    } else {
                        Err(("invalid_credentials", false))
                    }
                }
                _ => Err(("invalid_credentials", false)),
            };

            match auth_res {
                Ok(device_name) => {
                    let my_id = handle.next_session_id.fetch_add(1, Ordering::AcqRel);
                    handle.active_session_id.store(my_id, Ordering::Release);
                    handle.connected.store(true, Ordering::Release);
                    let replaced_existing = st.connected_device.is_some();
                    st.active_client_is_pwa = is_pwa;
                    st.connected_device = Some(device_name.clone());
                    {
                        let mut ob = lock_unpoison(&handle.outbox);
                        ob.kick_active = false;
                        ob.pending_sounds.clear();
                        // Enqueue cached snapshots for immediate first render
                        ob.pending_state = ob.cached_state.clone();
                        ob.pending_frame = ob.cached_frame.clone();
                        ob.pending_hub = ob.cached_hub.clone();
                    }
                    AuthDecision::Accepted {
                        my_id,
                        device_name,
                        token: st.token.clone(),
                        pc_name: st.pc_name.clone(),
                        replaced_existing,
                    }
                }
                Err((reason, pin_rotated)) => AuthDecision::Rejected {
                    reason,
                    close_disabled: false,
                    pin_rotated,
                },
            }
        }
    };

    let (my_id, device_name, token, pc_name, replaced_existing) = match decision {
        AuthDecision::Accepted {
            my_id,
            device_name,
            token,
            pc_name,
            replaced_existing,
        } => (my_id, device_name, token, pc_name, replaced_existing),
        AuthDecision::Rejected {
            reason,
            close_disabled,
            pin_rotated,
        } => {
            if pin_rotated {
                handle
                    .bus
                    .send(AppEvent::RemoteCommand(RemoteCommand::StateChanged));
            }
            let _ = ws.send(Message::Text(format!(
                r#"{{"type":"auth_err","reason":"{reason}"}}"#
            )));
            if close_disabled {
                let _ = ws.close(Some(CloseFrame {
                    code: CloseCode::Normal,
                    reason: "disabled".into(),
                }));
            } else {
                let _ = ws.close(None);
            }
            return;
        }
    };

    let ok_payload = serde_json::json!({
        "type": "auth_ok",
        "token": token,
        "pcName": pc_name,
        "protocolVersion": PROTOCOL_VERSION,
    });
    if ws.send(Message::Text(ok_payload.to_string())).is_err() {
        rollback_failed_auth_ok(&handle, my_id, replaced_existing);
        return;
    }

    handle
        .bus
        .send(AppEvent::RemoteCommand(RemoteCommand::ClientConnected {
            device_name: device_name.clone(),
        }));

    let _ = ws
        .get_ref()
        .inner_ref()
        .set_read_timeout(Some(Duration::from_millis(14)));
    let _ = ws
        .get_ref()
        .inner_ref()
        .set_write_timeout(Some(Duration::from_millis(1500)));

    let mut last_rx = Instant::now();
    let mut last_ping = Instant::now();

    run_client_loop(
        &handle,
        &mut ws,
        my_id,
        is_browser_origin,
        &mut last_rx,
        &mut last_ping,
    );

    // Clean up if we are still the active session
    let emitted_disconnect = {
        let mut st = lock_unpoison(&handle.shared);
        if handle.active_session_id.load(Ordering::Acquire) == my_id {
            handle.connected.store(false, Ordering::Release);
            st.connected_device = None;
            st.active_client_is_pwa = false;
            true
        } else {
            false
        }
    };
    if emitted_disconnect {
        handle
            .bus
            .send(AppEvent::RemoteCommand(RemoteCommand::ClientDisconnected));
    }
}

struct DrainedOutbox {
    kick: bool,
    state_msg: Option<Arc<str>>,
    hub_msg: Option<Arc<str>>,
    frame_msg: Option<Arc<[u8]>>,
    sounds: Vec<String>,
}

enum OutboxDrain {
    Replaced,
    Drained(DrainedOutbox),
}

fn drain_outbox_for_session(handle: &RemoteServerHandle, my_id: u64) -> OutboxDrain {
    let mut ob = lock_unpoison(&handle.outbox);
    if handle.active_session_id.load(Ordering::Acquire) != my_id {
        return OutboxDrain::Replaced;
    }
    let kick = ob.kick_active;
    if kick {
        ob.kick_active = false;
    }
    let state_msg = ob.pending_state.take();
    let hub_msg = ob.pending_hub.take();
    let frame_msg = ob.pending_frame.take();
    let mut sounds = Vec::new();
    while let Some(s) = ob.pending_sounds.pop_front() {
        sounds.push(s);
    }
    OutboxDrain::Drained(DrainedOutbox {
        kick,
        state_msg,
        hub_msg,
        frame_msg,
        sounds,
    })
}

fn rollback_failed_auth_ok(handle: &RemoteServerHandle, my_id: u64, replaced_existing: bool) {
    let emitted_disconnect = {
        let mut st = lock_unpoison(&handle.shared);
        if handle.active_session_id.load(Ordering::Acquire) == my_id {
            handle.connected.store(false, Ordering::Release);
            st.connected_device = None;
            st.active_client_is_pwa = false;
            replaced_existing
        } else {
            false
        }
    };
    if emitted_disconnect {
        handle
            .bus
            .send(AppEvent::RemoteCommand(RemoteCommand::ClientDisconnected));
    }
}

fn run_client_loop(
    handle: &RemoteServerHandle,
    ws: &mut WebSocket<PrefixedStream>,
    my_id: u64,
    is_pwa: bool,
    last_rx: &mut Instant,
    last_ping: &mut Instant,
) {
    'client_loop: loop {
        if handle.active_session_id.load(Ordering::Acquire) != my_id {
            let _ = ws.close(Some(CloseFrame {
                code: CloseCode::Normal,
                reason: "replaced".into(),
            }));
            break 'client_loop;
        }
        let disabled_for_me = {
            let st = lock_unpoison(&handle.shared);
            if is_pwa {
                !st.ios_pwa_enabled
            } else {
                !st.enabled
            }
        };
        if disabled_for_me {
            let _ = ws.close(Some(CloseFrame {
                code: CloseCode::Normal,
                reason: "disabled".into(),
            }));
            break 'client_loop;
        }

        // Drain outbox while guarding session ownership under the outbox lock
        let OutboxDrain::Drained(DrainedOutbox {
            kick,
            state_msg,
            hub_msg,
            frame_msg,
            sounds,
        }) = drain_outbox_for_session(handle, my_id)
        else {
            let _ = ws.close(Some(CloseFrame {
                code: CloseCode::Normal,
                reason: "replaced".into(),
            }));
            break 'client_loop;
        };

        if kick {
            let _ = ws.close(Some(CloseFrame {
                code: CloseCode::Policy,
                reason: "unpaired".into(),
            }));
            break 'client_loop;
        }

        if let Some(s) = state_msg {
            if ws.send(Message::Text(s.to_string())).is_err() {
                break 'client_loop;
            }
        }
        if let Some(h) = hub_msg {
            if ws.send(Message::Text(h.to_string())).is_err() {
                break 'client_loop;
            }
        }
        if let Some(f) = frame_msg {
            if ws.send(Message::Binary(f.to_vec())).is_err() {
                break 'client_loop;
            }
        }
        for snd in sounds {
            if ws.send(Message::Text(snd)).is_err() {
                break 'client_loop;
            }
        }

        // Keepalive ping every 12s; drop dead peer after 32s silence
        let now = Instant::now();
        if now.duration_since(*last_ping) >= Duration::from_secs(12) {
            *last_ping = now;
            if ws.send(Message::Ping(vec![1, 2, 3, 4])).is_err() {
                break 'client_loop;
            }
        }
        if now.duration_since(*last_rx) >= Duration::from_secs(32) {
            break 'client_loop;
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
                break 'client_loop;
            }
            Ok(_) => {
                *last_rx = Instant::now();
            }
            Err(tungstenite::Error::Io(ref e))
                if e.kind() == ErrorKind::WouldBlock || e.kind() == ErrorKind::TimedOut => {}
            Err(_) => {
                break 'client_loop;
            }
        }
    }
}

fn dispatch_client_text(
    handle: &RemoteServerHandle,
    ws: &mut WebSocket<PrefixedStream>,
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
        ClientMsg::SetVolume { level } => RemoteCommand::SetVolume(level.min(100)),
        ClientMsg::ToggleMute => RemoteCommand::ToggleMute,
        ClientMsg::Pair { .. } | ClientMsg::Auth { .. } => return,
    };
    handle.bus.send(AppEvent::RemoteCommand(cmd));
}

fn run_udp_discovery(handle: RemoteServerHandle) {
    loop {
        {
            let mut st = lock_unpoison(&handle.shared);
            if !st.enabled {
                st.udp_worker_active = false;
                return;
            }
        }

        let sock = match UdpSocket::bind(("0.0.0.0", DISCOVERY_UDP_PORT)) {
            Ok(s) => s,
            Err(_) => {
                // Fallback ephemeral socket if discovery port is busy; still broadcasts
                match UdpSocket::bind("0.0.0.0:0") {
                    Ok(s) => s,
                    Err(_) => {
                        let mut st = lock_unpoison(&handle.shared);
                        st.udp_worker_active = false;
                        return;
                    }
                }
            }
        };
        let _ = sock.set_broadcast(true);
        let _ = sock.set_nonblocking(true);

        let mut last_bcast = Instant::now().checked_sub(Duration::from_secs(5));
        let mut buf = [0u8; 512];

        loop {
            if !lock_unpoison(&handle.shared).enabled {
                break;
            }

            let make_beacon = || -> Option<Vec<u8>> {
                let st = lock_unpoison(&handle.shared);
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

            // Periodic broadcast every 1.6s using cached local IPv4 list (20s TTL)
            if last_bcast.is_none_or(|t| t.elapsed() >= Duration::from_millis(1600)) {
                last_bcast = Some(Instant::now());
                if let Some(payload) = make_beacon() {
                    let _ = sock.send_to(&payload, ("255.255.255.255", DISCOVERY_UDP_PORT));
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
        // `sock` is dropped here before re-checking `enabled` and clearing `udp_worker_active`.
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn reserve_free_port() -> u16 {
        let listener = TcpListener::bind(("127.0.0.1", 0)).expect("bind ephemeral port");
        listener.local_addr().unwrap().port()
    }

    fn http_request(addr: SocketAddr, method: &str, path: &str) -> (String, Vec<u8>) {
        let mut stream = TcpStream::connect(addr).expect("connect http");
        stream
            .set_read_timeout(Some(Duration::from_secs(3)))
            .unwrap();
        stream
            .set_write_timeout(Some(Duration::from_secs(3)))
            .unwrap();
        let req = format!("{method} {path} HTTP/1.1\r\nHost: {addr}\r\nConnection: close\r\n\r\n");
        stream.write_all(req.as_bytes()).unwrap();
        let mut raw = Vec::new();
        stream.read_to_end(&mut raw).unwrap();
        let header_end = find_header_end(&raw).expect("http response header end");
        let headers = String::from_utf8_lossy(&raw[..header_end]).into_owned();
        let body = raw[header_end + 4..].to_vec();
        (headers, body)
    }

    fn wait_until(timeout: Duration, mut cond: impl FnMut() -> bool) -> bool {
        let deadline = Instant::now() + timeout;
        while Instant::now() < deadline {
            if cond() {
                return true;
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        cond()
    }

    #[test]
    fn android_display_loopback() {
        // Use an ephemeral localhost socket. No discovery, LAN listener or persisted pairing.
        let (bus, rx) = EventBus::new();
        let handle = RemoteServerHandle::new(bus, true, 0, String::new(), "Test".into());
        let pin = lock_unpoison(&handle.shared).pin.clone();
        let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
        let addr = listener.local_addr().unwrap();
        let server = handle.clone();
        let thread = std::thread::spawn(move || {
            let (stream, _) = listener.accept().unwrap();
            handle_ws_client(server, stream);
        });
        let stream = TcpStream::connect(addr).unwrap();
        let timeout = Duration::from_secs(5);
        stream.set_read_timeout(Some(timeout)).unwrap();
        let (mut client, _) = tungstenite::client(format!("ws://{addr}/"), stream).unwrap();
        let pair = serde_json::json!({"type":"pair", "pin":pin, "deviceName":"Display"});
        client.send(Message::Text(pair.to_string())).unwrap();
        let msg = client.read().unwrap();
        let reply: serde_json::Value = serde_json::from_str(msg.to_text().unwrap()).unwrap();
        assert_eq!(reply["type"], "auth_ok");
        assert_eq!(reply["protocolVersion"], 1);
        assert!(matches!(rx.recv_timeout(timeout).unwrap(),
            AppEvent::RemoteCommand(RemoteCommand::ClientConnected { device_name }) if device_name == "Display"));
        handle.push_frame(&vec![Rgba(9, 17, 29, 255); 180 * 158], 180, 158, true);
        let frame = client.read().unwrap().into_data();
        assert_eq!(&frame[..8], &[1, 1, 180, 0, 158, 0, 0, 0]);
        let mut pixels = Vec::new();
        flate2::read::ZlibDecoder::new(&frame[8..])
            .read_to_end(&mut pixels)
            .unwrap();
        assert_eq!(pixels, [9, 17, 29, 255].repeat(180 * 158));
        client
            .send(Message::Text(r#"{"type":"pet_tap"}"#.into()))
            .unwrap();
        assert!(matches!(
            rx.recv_timeout(timeout).unwrap(),
            AppEvent::RemoteCommand(RemoteCommand::PetTap)
        ));
        client
            .send(Message::Text(r#"{"type":"set_volume","level":73}"#.into()))
            .unwrap();
        assert!(matches!(
            rx.recv_timeout(timeout).unwrap(),
            AppEvent::RemoteCommand(RemoteCommand::SetVolume(73))
        ));
        client
            .send(Message::Text(r#"{"type":"toggle_mute"}"#.into()))
            .unwrap();
        assert!(matches!(
            rx.recv_timeout(timeout).unwrap(),
            AppEvent::RemoteCommand(RemoteCommand::ToggleMute)
        ));
        client.close(None).unwrap();
        thread.join().unwrap();
        assert!(!handle.is_connected());
    }

    #[test]
    fn lazy_lifecycle_and_single_port_http_ws_multiplexing() {
        let port = reserve_free_port();
        let (bus, rx) = EventBus::new();
        let handle = RemoteServerHandle::start(bus, false, port, String::new(), "Test".into());

        // 1. Both flags false -> zero workers, zero bound sockets
        assert!(!handle.is_enabled());
        assert!(!handle.ios_pwa_enabled());
        {
            let st = lock_unpoison(&handle.shared);
            assert!(!st.running);
            assert!(!st.tcp_worker_active);
            assert!(!st.udp_worker_active);
        }
        {
            let probe = TcpListener::bind(("0.0.0.0", port))
                .expect("port must remain unbound when both features are disabled");
            drop(probe);
        }

        // 2. Enable iOS PWA only -> TCP server starts lazily, UDP discovery stays off
        handle.set_ios_pwa_enabled(true);
        assert!(handle.ios_pwa_enabled());
        assert!(
            wait_until(Duration::from_secs(2), || handle.status().running),
            "TCP listener should start when iOS PWA is enabled"
        );
        assert!(
            !lock_unpoison(&handle.shared).udp_worker_active,
            "UDP discovery must not spawn when Android display is disabled"
        );

        let addr = SocketAddr::from(([127, 0, 0, 1], port));

        // 3. HTTP endpoints on the multiplexed port
        let (hdr, body) = http_request(addr, "GET", "/?pin=123456");
        assert!(hdr.starts_with("HTTP/1.1 200 OK"), "hdr={hdr}");
        assert!(hdr.to_ascii_lowercase().contains("text/html"));
        assert!(hdr.to_ascii_lowercase().contains("no-store"));
        assert_eq!(body, ios_pwa::INDEX_HTML.as_bytes());

        let (hdr_head, body_head) = http_request(addr, "HEAD", "/");
        assert!(hdr_head.starts_with("HTTP/1.1 200 OK"));
        assert!(hdr_head.contains(&format!("Content-Length: {}", ios_pwa::INDEX_HTML.len())));
        assert!(body_head.is_empty());

        for manifest_path in ["/manifest.webmanifest", "/manifest.json"] {
            let (hdr_m, body_m) = http_request(addr, "GET", manifest_path);
            assert!(hdr_m.starts_with("HTTP/1.1 200 OK"));
            assert!(hdr_m.to_ascii_lowercase().contains("application/manifest+json"));
            assert_eq!(body_m, ios_pwa::MANIFEST_JSON.as_bytes());
        }

        for icon_path in [
            "/icon-180.png",
            "/apple-touch-icon.png",
            "/apple-touch-icon-precomposed.png",
            "/favicon.ico",
        ] {
            let (hdr_i, body_i) = http_request(addr, "GET", icon_path);
            assert!(hdr_i.starts_with("HTTP/1.1 200 OK"));
            assert!(hdr_i.to_ascii_lowercase().contains("image/png"));
            assert_eq!(&body_i[..8], b"\x89PNG\r\n\x1a\n");
            assert_eq!(body_i, ios_pwa::icon_180_png());
        }

        let (hdr_512, body_512) = http_request(addr, "GET", "/icon-512.png");
        assert!(hdr_512.starts_with("HTTP/1.1 200 OK"));
        assert_eq!(&body_512[..8], b"\x89PNG\r\n\x1a\n");
        assert_eq!(body_512, ios_pwa::icon_512_png());

        let (hdr_404, _) = http_request(addr, "GET", "/missing");
        assert!(hdr_404.starts_with("HTTP/1.1 404 Not Found"));

        // 4. WebSocket upgrade on the exact same port (PWA Origin), with pre-auth Ping tolerance & neutral default name
        let pin = lock_unpoison(&handle.shared).pin.clone();
        let stream = TcpStream::connect(addr).expect("connect ws on same port");
        let timeout = Duration::from_secs(5);
        stream.set_read_timeout(Some(timeout)).unwrap();
        let mut ws_req = tungstenite::client::IntoClientRequest::into_client_request(
            format!("ws://{addr}/"),
        )
        .unwrap();
        ws_req.headers_mut().insert(
            tungstenite::http::header::ORIGIN,
            format!("http://{addr}").parse().unwrap(),
        );
        let (mut ws_client, _) = tungstenite::client(ws_req, stream).unwrap();

        // Pre-auth Ping should receive Pong without dropping the socket
        ws_client.send(Message::Ping(vec![7, 8, 9])).unwrap();
        assert!(matches!(ws_client.read().unwrap(), Message::Pong(p) if p == vec![7, 8, 9]));

        let pair = serde_json::json!({"type": "pair", "pin": pin, "deviceName": ""});
        ws_client.send(Message::Text(pair.to_string())).unwrap();
        let auth_msg = ws_client.read().unwrap();
        let reply: serde_json::Value =
            serde_json::from_str(auth_msg.to_text().unwrap()).unwrap();
        assert_eq!(reply["type"], "auth_ok");
        assert_eq!(reply["protocolVersion"], PROTOCOL_VERSION);

        assert!(matches!(
            rx.recv_timeout(timeout).unwrap(),
            AppEvent::RemoteCommand(RemoteCommand::ClientConnected { device_name })
                if device_name == DEFAULT_DEVICE_NAME
        ));

        handle.push_frame(&vec![Rgba(12, 34, 56, 255); 180 * 158], 180, 158, false);
        let frame = ws_client.read().unwrap().into_data();
        assert_eq!(&frame[..8], &[1, 0, 180, 0, 158, 0, 0, 0]);
        let mut decoded = Vec::new();
        flate2::read::ZlibDecoder::new(&frame[8..])
            .read_to_end(&mut decoded)
            .unwrap();
        assert_eq!(decoded, [12, 34, 56, 255].repeat(180 * 158));

        // 5. Disabling both flags shuts down active client, drops TcpListener, and exits worker thread
        handle.set_ios_pwa_enabled(false);
        assert!(
            wait_until(Duration::from_secs(2), || {
                let st = lock_unpoison(&handle.shared);
                !st.running && !st.tcp_worker_active && !handle.is_connected()
            }),
            "server and worker thread should shut down cleanly when disabled"
        );
        let rebound = TcpListener::bind(("0.0.0.0", port))
            .expect("port must be released after disabling all remote modes");
        drop(rebound);
    }

    #[test]
    fn plain_http_returns_403_when_ios_pwa_disabled() {
        let (bus, _rx) = EventBus::new();
        let handle = RemoteServerHandle::new(bus, true, 0, String::new(), "Test".into());
        let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
        let addr = listener.local_addr().unwrap();
        let server = handle.clone();
        let th = std::thread::spawn(move || {
            let (stream, _) = listener.accept().unwrap();
            handle_tcp_client(server, stream);
        });

        let (hdr, body) = http_request(addr, "GET", "/");
        assert!(hdr.starts_with("HTTP/1.1 403 Forbidden"), "hdr={hdr}");
        assert!(body.is_empty());
        th.join().unwrap();
    }

    #[test]
    fn reusable_frame_compressor_produces_valid_zlib_frames_across_pushes() {
        let mut comp = FrameCompressor::new();
        let w = 180u16;
        let h = 158u16;
        let count = (w as usize) * (h as usize);

        // Push 1: solid fill, sleep = true
        let f1 = vec![Rgba(10, 20, 30, 255); count];
        let (h1, p1) = comp.compress_frame(&f1, w, h, true).expect("frame 1");
        assert_eq!(&p1[..8], &[FRAME_MAGIC, FRAME_FLAG_SLEEP, 180, 0, 158, 0, 0, 0]);
        let mut dec1 = Vec::new();
        flate2::read::ZlibDecoder::new(&p1[8..])
            .read_to_end(&mut dec1)
            .unwrap();
        assert_eq!(dec1.len(), count * 4);
        assert_eq!(&dec1[..4], &[10, 20, 30, 255]);

        // Push 2: high-entropy gradient pattern, sleep = false (tests buffer growth & reset)
        let f2: Vec<Rgba> = (0..count)
            .map(|i| {
                let v = (i.wrapping_mul(2654435761) >> 24) as u8;
                Rgba(v, v.wrapping_add(53), v.wrapping_mul(3), 255)
            })
            .collect();
        let (h2, p2) = comp.compress_frame(&f2, w, h, false).expect("frame 2");
        assert_ne!(h1, h2);
        assert_eq!(&p2[..8], &[FRAME_MAGIC, 0, 180, 0, 158, 0, 0, 0]);
        let mut dec2 = Vec::new();
        flate2::read::ZlibDecoder::new(&p2[8..])
            .read_to_end(&mut dec2)
            .unwrap();
        assert_eq!(dec2.len(), count * 4);
        for (i, px) in f2.iter().enumerate() {
            assert_eq!(&dec2[i * 4..i * 4 + 4], &[px.0, px.1, px.2, px.3]);
        }

        // Push 3: identical to Push 1 -> identical packet bytes & hash
        let (h3, p3) = comp.compress_frame(&f1, w, h, true).expect("frame 3");
        assert_eq!(h3, h1);
        assert_eq!(p3, p1);
    }

    #[test]
    fn ios_pwa_qr_url_formatting_and_lan_selection() {
        // Prefers real 192.168.x.y over 10.x, 172.16-31.x, virtual .1 adapters, and skips link-local/loopback
        let ips = vec![
            "127.0.0.1".to_string(),
            "169.254.12.34".to_string(),
            "192.168.56.1".to_string(),
            "172.24.0.1".to_string(),
            "10.0.0.42".to_string(),
            "192.168.1.25".to_string(),
        ];
        assert_eq!(
            format_ios_pwa_qr_url(&ips, DEFAULT_WS_PORT, "042789").as_deref(),
            Some("http://192.168.1.25:47831/?pin=042789")
        );

        // Falls back to 10.x.y.z over virtual 192.168.56.1
        let ips_10 = vec!["192.168.56.1".to_string(), "10.10.0.8".to_string()];
        assert_eq!(
            format_ios_pwa_qr_url(&ips_10, 47831, "123456").as_deref(),
            Some("http://10.10.0.8:47831/?pin=123456")
        );

        // Returns None if only loopback / link-local exist
        let ips_none = vec!["127.0.0.1".to_string(), "169.254.1.2".to_string()];
        assert_eq!(format_ios_pwa_qr_url(&ips_none, 47831, "123456"), None);

        // Handle method returns either None (no LAN) or well-formed http://<ip>:<port>/?pin=<6-digits>
        let (bus, _rx) = EventBus::new();
        let handle = RemoteServerHandle::new(bus, false, 47831, String::new(), "Test".into());
        let pin = lock_unpoison(&handle.shared).pin.clone();
        assert_eq!(pin.len(), 6);
        assert!(pin.chars().all(|c| c.is_ascii_digit()));
        if let Some(url) = handle.ios_pwa_qr_url() {
            assert!(url.starts_with("http://"), "url={url}");
            assert!(url.ends_with(&format!(":47831/?pin={pin}")), "url={url}");
        }
    }

    #[test]
    fn http_keep_alive_serves_multiple_pwa_assets_on_single_socket_and_dedups_hub() {
        let (bus, _rx) = EventBus::new();
        let handle = RemoteServerHandle::new(bus, false, 0, String::new(), "Test".into());
        handle.shared.lock().unwrap().ios_pwa_enabled = true;

        // Verify push_hub_json deduplicates identical payloads and shares Arc<str>
        handle.push_hub_json(r#"{"type":"hub","v":1}"#.to_string());
        let ptr1 = lock_unpoison(&handle.outbox)
            .cached_hub
            .as_ref()
            .unwrap()
            .as_ptr();
        handle.push_hub_json(r#"{"type":"hub","v":1}"#.to_string());
        let ptr2 = lock_unpoison(&handle.outbox)
            .cached_hub
            .as_ref()
            .unwrap()
            .as_ptr();
        assert_eq!(ptr1, ptr2, "identical hub JSON must be deduplicated without reallocating");

        let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
        let addr = listener.local_addr().unwrap();
        let server = handle.clone();
        let th = std::thread::spawn(move || {
            let (stream, _) = listener.accept().unwrap();
            handle_tcp_client(server, stream);
        });

        let mut stream = TcpStream::connect(addr).unwrap();
        stream.set_read_timeout(Some(Duration::from_secs(3))).unwrap();
        stream.set_write_timeout(Some(Duration::from_secs(3))).unwrap();

        let mut rx_buf = Vec::new();
        let read_one = |stream: &mut TcpStream, buf: &mut Vec<u8>| -> (String, Vec<u8>) {
            let mut tmp = [0u8; 2048];
            let hdr_end = loop {
                if let Some(pos) = find_header_end(buf) {
                    break pos;
                }
                let n = stream.read(&mut tmp).unwrap();
                assert!(n > 0, "unexpected EOF waiting for HTTP keep-alive headers");
                buf.extend_from_slice(&tmp[..n]);
            };
            let hdr = String::from_utf8_lossy(&buf[..hdr_end]).into_owned();
            let content_len: usize = hdr
                .split("\r\n")
                .find_map(|l| {
                    let (k, v) = l.split_once(':')?;
                    k.trim()
                        .eq_ignore_ascii_case("content-length")
                        .then(|| v.trim().parse().ok())
                        .flatten()
                })
                .unwrap_or(0);
            let total = hdr_end + 4 + content_len;
            while buf.len() < total {
                let n = stream.read(&mut tmp).unwrap();
                assert!(n > 0, "unexpected EOF waiting for HTTP keep-alive body");
                buf.extend_from_slice(&tmp[..n]);
            }
            let body = buf[hdr_end + 4..total].to_vec();
            buf.drain(..total);
            (hdr, body)
        };

        for (i, (path, expected_body, conn_hdr)) in [
            ("/", ios_pwa::INDEX_HTML.as_bytes(), "keep-alive"),
            ("/manifest.json", ios_pwa::MANIFEST_JSON.as_bytes(), "keep-alive"),
            ("/icon-180.png", ios_pwa::icon_180_png(), "close"),
        ]
        .into_iter()
        .enumerate()
        {
            let req = format!("GET {path} HTTP/1.1\r\nHost: {addr}\r\nConnection: {conn_hdr}\r\n\r\n");
            stream.write_all(req.as_bytes()).unwrap();
            let (hdr, body) = read_one(&mut stream, &mut rx_buf);
            assert!(hdr.starts_with("HTTP/1.1 200 OK"), "req {i} hdr={hdr}");
            assert_eq!(body, expected_body, "req {i} body mismatch");
        }
        th.join().unwrap();
    }

    #[test]
    fn disabling_ios_pwa_kicks_active_pwa_client_even_while_android_enabled() {
        let (bus, rx) = EventBus::new();
        let handle = RemoteServerHandle::new(bus, true, 0, String::new(), "Test".into());
        lock_unpoison(&handle.shared).ios_pwa_enabled = true;
        let pin = lock_unpoison(&handle.shared).pin.clone();

        let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
        let addr = listener.local_addr().unwrap();
        let server = handle.clone();
        let thread = std::thread::spawn(move || {
            let (stream, _) = listener.accept().unwrap();
            handle_tcp_client(server, stream);
        });

        let stream = TcpStream::connect(addr).unwrap();
        let timeout = Duration::from_secs(3);
        stream.set_read_timeout(Some(timeout)).unwrap();
        let mut ws_req = tungstenite::client::IntoClientRequest::into_client_request(
            format!("ws://{addr}/"),
        )
        .unwrap();
        ws_req.headers_mut().insert(
            tungstenite::http::header::ORIGIN,
            format!("http://{addr}").parse().unwrap(),
        );
        let (mut client, _) = tungstenite::client(ws_req, stream).unwrap();
        let pair = serde_json::json!({
            "type": "pair",
            "pin": pin,
            "deviceName": "iPhone / iPad (PWA)"
        });
        client.send(Message::Text(pair.to_string())).unwrap();
        let msg = client.read().unwrap();
        let reply: serde_json::Value = serde_json::from_str(msg.to_text().unwrap()).unwrap();
        assert_eq!(reply["type"], "auth_ok");
        assert!(matches!(
            rx.recv_timeout(timeout).unwrap(),
            AppEvent::RemoteCommand(RemoteCommand::ClientConnected { .. })
        ));
        assert!(lock_unpoison(&handle.shared).active_client_is_pwa);

        // Turn OFF iOS PWA while Android Display remains ON -> PWA client must be kicked immediately
        handle.set_ios_pwa_enabled(false);
        assert!(handle.is_enabled(), "Android display stays enabled");
        assert!(
            matches!(
                rx.recv_timeout(timeout).unwrap(),
                AppEvent::RemoteCommand(RemoteCommand::ClientDisconnected)
            ),
            "disabling iOS PWA must disconnect active PWA client and emit ClientDisconnected"
        );
        thread.join().unwrap();
        assert!(!handle.is_connected());
        assert!(!lock_unpoison(&handle.shared).active_client_is_pwa);
        assert!(
            !lock_unpoison(&handle.outbox).kick_active,
            "disabling iOS PWA must not leave stale kick_active set"
        );

        // Subsequent PWA WebSocket upgrade WITH Origin header while ios_pwa_enabled == false
        // and Android enabled == true must be rejected immediately with 403 Forbidden!
        let listener2 = TcpListener::bind(("127.0.0.1", 0)).unwrap();
        let addr2 = listener2.local_addr().unwrap();
        let server2 = handle.clone();
        let th2 = std::thread::spawn(move || {
            let (stream, _) = listener2.accept().unwrap();
            handle_tcp_client(server2, stream);
        });
        let mut raw_ws = TcpStream::connect(addr2).unwrap();
        raw_ws.set_read_timeout(Some(timeout)).unwrap();
        let upgrade_req = format!(
            "GET / HTTP/1.1\r\nHost: {addr2}\r\nUpgrade: websocket\r\nConnection: Upgrade\r\nSec-WebSocket-Key: dGhlIHNhbXBsZSBub25jZQ==\r\nSec-WebSocket-Version: 13\r\nOrigin: http://{addr2}\r\n\r\n"
        );
        raw_ws.write_all(upgrade_req.as_bytes()).unwrap();
        let mut resp = Vec::new();
        let _ = raw_ws.read_to_end(&mut resp);
        let resp_str = String::from_utf8_lossy(&resp);
        assert!(
            resp_str.starts_with("HTTP/1.1 403 Forbidden"),
            "PWA WS reconnect with Origin must be rejected with 403, got: {resp_str}"
        );
        th2.join().unwrap();
        assert!(
            rx.try_recv().is_err(),
            "rejected PWA WS reconnect must not emit ClientConnected/ClientDisconnected"
        );

        // Non-browser client WITHOUT Origin header cannot bypass `enabled == false` by spoofing
        // `deviceName` as PWA even when `ios_pwa_enabled == true`.
        handle.set_enabled(false);
        handle.set_ios_pwa_enabled(true);
        let listener3 = TcpListener::bind(("127.0.0.1", 0)).unwrap();
        let addr3 = listener3.local_addr().unwrap();
        let server3 = handle.clone();
        let th3 = std::thread::spawn(move || {
            let (stream, _) = listener3.accept().unwrap();
            handle_tcp_client(server3, stream);
        });
        let stream3 = TcpStream::connect(addr3).unwrap();
        stream3.set_read_timeout(Some(timeout)).unwrap();
        let (mut client3, _) = tungstenite::client(format!("ws://{addr3}/"), stream3).unwrap();
        client3
            .send(Message::Text(
                serde_json::json!({
                    "type": "pair",
                    "pin": pin,
                    "deviceName": "iPhone / iPad (PWA)"
                })
                .to_string(),
            ))
            .unwrap();
        let err_msg = client3.read().unwrap();
        let err_json: serde_json::Value =
            serde_json::from_str(err_msg.to_text().unwrap()).unwrap();
        assert_eq!(err_json["type"], "auth_err");
        assert_eq!(err_json["reason"], "disabled");
        match client3.read() {
            Ok(Message::Close(Some(cf))) => assert_eq!(cf.reason, "disabled"),
            other => panic!("expected Close(disabled) for disabled Android reconnect, got {other:?}"),
        }
        th3.join().unwrap();
        assert!(
            rx.try_recv().is_err(),
            "rejected non-Origin client must not emit ClientConnected/ClientDisconnected"
        );
    }

    #[test]
    fn pin_lockout_and_auto_rotation_after_five_failed_attempts() {
        let (bus, rx) = EventBus::new();
        let handle = RemoteServerHandle::new(bus, true, 0, String::new(), "Test".into());
        let initial_pin = lock_unpoison(&handle.shared).pin.clone();
        let wrong_pin = if initial_pin == "000000" {
            "999999"
        } else {
            "000000"
        };
        let timeout = Duration::from_secs(3);

        let send_pair = |h: &RemoteServerHandle, pin_try: &str| -> serde_json::Value {
            let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
            let addr = listener.local_addr().unwrap();
            let srv = h.clone();
            let th = std::thread::spawn(move || {
                let (stream, _) = listener.accept().unwrap();
                handle_tcp_client(srv, stream);
            });
            let stream = TcpStream::connect(addr).unwrap();
            stream.set_read_timeout(Some(timeout)).unwrap();
            let (mut client, _) = tungstenite::client(format!("ws://{addr}/"), stream).unwrap();
            client
                .send(Message::Text(
                    serde_json::json!({
                        "type": "pair",
                        "pin": pin_try,
                        "deviceName": "Probe"
                    })
                    .to_string(),
                ))
                .unwrap();
            let reply_msg = client.read().unwrap();
            let reply: serde_json::Value =
                serde_json::from_str(reply_msg.to_text().unwrap()).unwrap();
            let _ = client.close(None);
            th.join().unwrap();
            reply
        };

        for attempt in 1..=5 {
            let reply = send_pair(&handle, wrong_pin);
            assert_eq!(
                reply["type"], "auth_err",
                "attempt {attempt} must fail with auth_err"
            );
            assert_eq!(
                reply["reason"], "invalid_credentials",
                "attempt {attempt} must report invalid_credentials"
            );
        }

        let rotated_pin = {
            let st = lock_unpoison(&handle.shared);
            assert!(
                st.pin_locked_until.is_some_and(|u| u > Instant::now()),
                "PIN lockout must be active after 5 failed attempts"
            );
            assert_eq!(st.failed_pin_attempts, 0, "failed counter must reset after rotation");
            assert_ne!(st.pin, initial_pin, "PIN must rotate automatically after 5 failures");
            st.pin.clone()
        };
        assert!(
            matches!(
                rx.recv_timeout(timeout).unwrap(),
                AppEvent::RemoteCommand(RemoteCommand::StateChanged)
            ),
            "PIN auto-rotation must notify the UI thread via RemoteCommand::StateChanged"
        );

        // 6th attempt even with the newly rotated PIN must be immediately rejected as locked
        let locked_reply = send_pair(&handle, &rotated_pin);
        assert_eq!(locked_reply["type"], "auth_err");
        assert_eq!(locked_reply["reason"], "locked");

        // Explicit user PIN regeneration clears lockout so pairing works immediately
        let fresh_pin = handle.regenerate_pin();
        assert!(lock_unpoison(&handle.shared).pin_locked_until.is_none());
        let ok_reply = send_pair(&handle, &fresh_pin);
        assert_eq!(ok_reply["type"], "auth_ok");
    }

    #[test]
    fn host_and_origin_validation_blocks_cross_origin_and_dns_rebinding() {
        let port = 47831u16;
        let local_lan = Some(SocketAddr::from(([192, 168, 77, 88], port)));

        // Valid LAN Host + matching Origin -> Ok(true)
        let req_valid_lan =
            "GET / HTTP/1.1\r\nHost: 192.168.77.88:47831\r\nOrigin: http://192.168.77.88:47831\r\n";
        assert_eq!(
            validate_request_host_and_origin(req_valid_lan, local_lan, port),
            Ok(true)
        );

        // Trailing slash + case-insensitive Origin -> Ok(true)
        let req_valid_loopback =
            "GET / HTTP/1.1\r\nHost: LOCALHOST:47831\r\nOrigin: HTTP://127.0.0.1:47831/\r\n";
        assert_eq!(
            validate_request_host_and_origin(req_valid_loopback, local_lan, port),
            Ok(true)
        );

        // Android native client: Origin absent + valid Host -> Ok(false)
        let req_android = "GET / HTTP/1.1\r\nHost: 192.168.77.88:47831\r\n";
        assert_eq!(
            validate_request_host_and_origin(req_android, local_lan, port),
            Ok(false)
        );

        // Missing Host -> Err
        let req_no_host = "GET / HTTP/1.1\r\nUser-Agent: test\r\n";
        assert_eq!(
            validate_request_host_and_origin(req_no_host, local_lan, port),
            Err(())
        );

        // DNS rebinding / foreign Host -> Err
        let req_bad_host = "GET / HTTP/1.1\r\nHost: evil.attacker.test:47831\r\n";
        assert_eq!(
            validate_request_host_and_origin(req_bad_host, local_lan, port),
            Err(())
        );

        // Cross-site Origin -> Err
        let req_evil_origin =
            "GET / HTTP/1.1\r\nHost: 127.0.0.1:47831\r\nOrigin: https://attacker.test\r\n";
        assert_eq!(
            validate_request_host_and_origin(req_evil_origin, local_lan, port),
            Err(())
        );

        // Wrong-port Origin -> Err
        let req_wrong_port_origin =
            "GET / HTTP/1.1\r\nHost: 127.0.0.1:47831\r\nOrigin: http://127.0.0.1:8080\r\n";
        assert_eq!(
            validate_request_host_and_origin(req_wrong_port_origin, local_lan, port),
            Err(())
        );

        // Null Origin -> Err
        let req_null_origin = "GET / HTTP/1.1\r\nHost: 127.0.0.1:47831\r\nOrigin: null\r\n";
        assert_eq!(
            validate_request_host_and_origin(req_null_origin, local_lan, port),
            Err(())
        );

        // Non-ASCII multi-byte UTF-8 headers must never panic on char-boundary slicing
        for utf8_req in [
            "GET / HTTP/1.1\r\nHost: 127.0.0.1:47831\r\nOrigin: éééé\r\n",
            "GET / HTTP/1.1\r\nHost: 127.0.0.1:47831\r\nOrigin: http://éééé\r\n",
            "GET / HTTP/1.1\r\nHost: éééé\r\n",
            "GET / HTTP/1.1\r\nHost: 127.0.0.1:47831\r\nOrigin: http://127.0.0.1:47831/é\r\n",
        ] {
            assert_eq!(
                validate_request_host_and_origin(utf8_req, local_lan, port),
                Err(()),
                "non-ASCII header must be cleanly rejected: {utf8_req:?}"
            );
        }

        // End-to-end TCP rejection on HTTP and WebSocket Upgrade with bad Host / cross-site Origin
        let (bus, _rx) = EventBus::new();
        let handle = RemoteServerHandle::new(bus, true, 0, String::new(), "Test".into());
        lock_unpoison(&handle.shared).ios_pwa_enabled = true;

        for raw_req in [
            "GET / HTTP/1.1\r\nHost: attacker.test:47831\r\nConnection: close\r\n\r\n".to_string(),
            "GET / HTTP/1.1\r\nHost: {ADDR}\r\nUpgrade: websocket\r\nConnection: Upgrade\r\nSec-WebSocket-Key: dGhlIHNhbXBsZSBub25jZQ==\r\nSec-WebSocket-Version: 13\r\nOrigin: https://attacker.test\r\n\r\n".to_string(),
        ] {
            let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
            let addr = listener.local_addr().unwrap();
            let srv = handle.clone();
            let th = std::thread::spawn(move || {
                let (stream, _) = listener.accept().unwrap();
                handle_tcp_client(srv, stream);
            });
            let mut s = TcpStream::connect(addr).unwrap();
            s.set_read_timeout(Some(Duration::from_secs(3))).unwrap();
            let payload = raw_req.replace("{ADDR}", &addr.to_string());
            s.write_all(payload.as_bytes()).unwrap();
            let mut resp = Vec::new();
            let _ = s.read_to_end(&mut resp);
            let resp_str = String::from_utf8_lossy(&resp);
            assert!(
                resp_str.starts_with("HTTP/1.1 403 Forbidden"),
                "expected 403 Forbidden, got: {resp_str}"
            );
            th.join().unwrap();
        }
    }

    #[test]
    fn replaced_session_does_not_steal_outbox_snapshots_or_kick_active() {
        let (bus, _rx) = EventBus::new();
        let handle = RemoteServerHandle::new(bus, true, 0, String::new(), "Test".into());
        let old_id = 1u64;
        let new_id = 2u64;
        handle.active_session_id.store(new_id, Ordering::Release);

        {
            let mut ob = lock_unpoison(&handle.outbox);
            ob.kick_active = true;
            ob.pending_state = Some(Arc::from(r#"{"type":"state"}"#));
            ob.pending_hub = Some(Arc::from(r#"{"type":"hub"}"#));
            ob.pending_frame = Some(Arc::from(vec![1u8, 2, 3, 4]));
            ob.pending_sounds
                .push_back(r#"{"type":"sound","kind":"click"}"#.to_string());
        }

        assert!(
            matches!(
                drain_outbox_for_session(&handle, old_id),
                OutboxDrain::Replaced
            ),
            "replaced session must get OutboxDrain::Replaced without draining outbox"
        );

        {
            let ob = lock_unpoison(&handle.outbox);
            assert!(
                ob.kick_active,
                "replaced session must not clear kick_active for the new session"
            );
            assert!(
                ob.pending_state.is_some(),
                "replaced session must not steal pending_state"
            );
            assert!(
                ob.pending_hub.is_some(),
                "replaced session must not steal pending_hub"
            );
            assert!(
                ob.pending_frame.is_some(),
                "replaced session must not steal pending_frame"
            );
            assert_eq!(
                ob.pending_sounds.len(),
                1,
                "replaced session must not steal pending_sounds"
            );
        }

        match drain_outbox_for_session(&handle, new_id) {
            OutboxDrain::Drained(drained) => {
                assert!(drained.kick);
                assert!(drained.state_msg.is_some());
                assert!(drained.hub_msg.is_some());
                assert!(drained.frame_msg.is_some());
                assert_eq!(drained.sounds.len(), 1);
            }
            OutboxDrain::Replaced => panic!("active session must drain its own outbox"),
        }
        assert!(!lock_unpoison(&handle.outbox).kick_active);
    }

    #[test]
    fn failed_auth_ok_rollback_emits_disconnect_when_replacing_existing_session() {
        let (bus, rx) = EventBus::new();
        let handle = RemoteServerHandle::new(bus, true, 0, String::new(), "Test".into());

        // Case 1: Fresh client (no existing session) fails auth_ok -> clears state, no ClientDisconnected
        let id1 = 1u64;
        handle.active_session_id.store(id1, Ordering::Release);
        handle.connected.store(true, Ordering::Release);
        {
            let mut st = lock_unpoison(&handle.shared);
            st.connected_device = Some("Phone A".into());
            st.active_client_is_pwa = true;
        }
        rollback_failed_auth_ok(&handle, id1, false);
        assert!(!handle.is_connected());
        assert!(lock_unpoison(&handle.shared).connected_device.is_none());
        assert!(!lock_unpoison(&handle.shared).active_client_is_pwa);
        assert!(
            rx.try_recv().is_err(),
            "fresh failed auth_ok must not emit spurious ClientDisconnected"
        );

        // Case 2: Replacing client fails auth_ok while still active -> clears state AND emits ClientDisconnected
        let id2 = 2u64;
        handle.active_session_id.store(id2, Ordering::Release);
        handle.connected.store(true, Ordering::Release);
        {
            let mut st = lock_unpoison(&handle.shared);
            st.connected_device = Some("Phone B".into());
            st.active_client_is_pwa = true;
        }
        rollback_failed_auth_ok(&handle, id2, true);
        assert!(!handle.is_connected());
        assert!(lock_unpoison(&handle.shared).connected_device.is_none());
        assert!(!lock_unpoison(&handle.shared).active_client_is_pwa);
        assert!(
            matches!(
                rx.recv_timeout(Duration::from_secs(1)).unwrap(),
                AppEvent::RemoteCommand(RemoteCommand::ClientDisconnected)
            ),
            "failed replacing auth_ok must emit ClientDisconnected so PC UI does not stay stuck"
        );

        // Case 3: Replacing client fails auth_ok AFTER a newer session already took over -> no-op
        let id3 = 3u64;
        handle.active_session_id.store(id3, Ordering::Release);
        handle.connected.store(true, Ordering::Release);
        {
            let mut st = lock_unpoison(&handle.shared);
            st.connected_device = Some("Phone C".into());
            st.active_client_is_pwa = false;
        }
        rollback_failed_auth_ok(&handle, id2, true);
        assert!(handle.is_connected());
        assert_eq!(
            lock_unpoison(&handle.shared).connected_device.as_deref(),
            Some("Phone C")
        );
        assert!(
            rx.try_recv().is_err(),
            "stale failed auth_ok rollback must not clear newer session or emit ClientDisconnected"
        );
    }
}
