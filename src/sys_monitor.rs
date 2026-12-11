use serde::Serialize;
use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use windows::core::PCWSTR;
use windows::Win32::Foundation::{ERROR_SUCCESS, FILETIME};
use windows::Win32::Graphics::Dxgi::{
    CreateDXGIFactory1, IDXGIFactory1, DXGI_ADAPTER_FLAG_SOFTWARE,
};
use windows::Win32::NetworkManagement::IpHelper::{FreeMibTable, GetIfTable2, MIB_IF_TABLE2};
use windows::Win32::NetworkManagement::Ndis::IfOperStatusUp;
use windows::Win32::Storage::FileSystem::{GetDiskFreeSpaceExW, GetDriveTypeW, GetLogicalDrives};
use windows::Win32::System::Performance::{
    PdhAddEnglishCounterW, PdhCloseQuery, PdhCollectQueryData, PdhGetFormattedCounterArrayW,
    PdhGetFormattedCounterValue, PdhOpenQueryW, PDH_FMT_COUNTERVALUE,
    PDH_FMT_COUNTERVALUE_ITEM_W, PDH_FMT_DOUBLE, PDH_MORE_DATA,
};
use windows::Win32::System::Power::{GetSystemPowerStatus, SYSTEM_POWER_STATUS};
use windows::Win32::System::SystemInformation::{
    GetTickCount64, GlobalMemoryStatusEx, MEMORYSTATUSEX,
};
use windows::Win32::System::Threading::GetSystemTimes;

use crate::events::{AppEvent, EventBus};
use crate::storage::AppSettings;

const DRIVE_FIXED: u32 = 3;
const IF_TYPE_SOFTWARE_LOOPBACK: u32 = 24;
const BYTES_PER_GB: f64 = 1024.0 * 1024.0 * 1024.0;
const BYTES_PER_MB: f64 = 1024.0 * 1024.0;
const BYTES_PER_KB: f64 = 1024.0;

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SysMetricsPayload {
    pub cpu_pct: f32,
    pub ram_pct: f32,
    pub ram_used_gb: f32,
    pub ram_total_gb: f32,
    pub gpu_pct: Option<f32>,
    pub vram_pct: Option<f32>,
    pub vram_used_gb: Option<f32>,
    pub vram_total_gb: Option<f32>,
    pub disk_read_mbs: f32,
    pub disk_write_mbs: f32,
    pub disk_letter: String,
    pub disk_used_pct: Option<f32>,
    pub disk_free_gb: Option<f32>,
    pub disk_total_gb: Option<f32>,
    pub net_down_kbs: f32,
    pub net_up_kbs: f32,
    pub battery_pct: Option<u8>,
    pub battery_charging: bool,
    pub uptime_sec: u64,
}

fn to_wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

fn filetime_to_u64(ft: FILETIME) -> u64 {
    ((ft.dwHighDateTime as u64) << 32) | (ft.dwLowDateTime as u64)
}

/// Lists fixed local drives on Windows (e.g. `["C:", "D:", "K:"]`).
pub fn list_local_drives() -> Vec<String> {
    let mut drives = Vec::new();
    let mask = unsafe { GetLogicalDrives() };
    for i in 0..26u8 {
        if (mask & (1u32 << i)) == 0 {
            continue;
        }
        let letter = (b'A' + i) as char;
        let root = format!("{letter}:\\");
        let wroot = to_wide(&root);
        let kind = unsafe { GetDriveTypeW(PCWSTR(wroot.as_ptr())) };
        if kind == DRIVE_FIXED {
            drives.push(format!("{letter}:"));
        }
    }
    if drives.is_empty() {
        drives.push("C:".to_string());
    }
    drives
}

fn normalize_drive(input: &str) -> String {
    let trimmed = input.trim();
    if let Some(first) = trimmed.chars().next() {
        if first.is_ascii_alphabetic() {
            return format!("{}:", first.to_ascii_uppercase());
        }
    }
    std::env::var("SystemDrive")
        .ok()
        .and_then(|s| s.chars().next())
        .filter(|c| c.is_ascii_alphabetic())
        .map(|c| format!("{}:", c.to_ascii_uppercase()))
        .unwrap_or_else(|| "C:".to_string())
}

fn sample_cpu_times() -> Option<(u64, u64, u64)> {
    let mut idle = FILETIME::default();
    let mut kernel = FILETIME::default();
    let mut user = FILETIME::default();
    unsafe {
        if GetSystemTimes(Some(&mut idle), Some(&mut kernel), Some(&mut user)).is_ok() {
            Some((
                filetime_to_u64(idle),
                filetime_to_u64(kernel),
                filetime_to_u64(user),
            ))
        } else {
            None
        }
    }
}

fn sample_ram() -> (f32, f32, f32) {
    let mut mem = MEMORYSTATUSEX {
        dwLength: std::mem::size_of::<MEMORYSTATUSEX>() as u32,
        ..Default::default()
    };
    unsafe {
        if GlobalMemoryStatusEx(&mut mem).is_ok() && mem.ullTotalPhys > 0 {
            let total = mem.ullTotalPhys as f64;
            let avail = mem.ullAvailPhys as f64;
            let used = (total - avail).max(0.0);
            let pct = ((used / total) * 100.0).clamp(0.0, 100.0) as f32;
            return (
                pct,
                (used / BYTES_PER_GB) as f32,
                (total / BYTES_PER_GB) as f32,
            );
        }
    }
    (0.0, 0.0, 0.0)
}

fn sample_disk_space(drive: &str) -> (Option<f32>, Option<f32>, Option<f32>) {
    let root = format!("{drive}\\");
    let wroot = to_wide(&root);
    let mut free_avail: u64 = 0;
    let mut total_bytes: u64 = 0;
    let mut total_free: u64 = 0;
    unsafe {
        if GetDiskFreeSpaceExW(
            PCWSTR(wroot.as_ptr()),
            Some(&mut free_avail),
            Some(&mut total_bytes),
            Some(&mut total_free),
        )
        .is_ok()
            && total_bytes > 0
        {
            let total = total_bytes as f64;
            let free = free_avail as f64;
            let used = (total - free).max(0.0);
            let pct = ((used / total) * 100.0).clamp(0.0, 100.0) as f32;
            return (
                Some(pct),
                Some((free / BYTES_PER_GB) as f32),
                Some((total / BYTES_PER_GB) as f32),
            );
        }
    }
    (None, None, None)
}

fn sample_battery() -> (Option<u8>, bool) {
    let mut status = SYSTEM_POWER_STATUS::default();
    unsafe {
        if GetSystemPowerStatus(&mut status).is_ok() {
            // 128 = no system battery; 255 = unknown status
            if (status.BatteryFlag & 128) != 0 || status.BatteryLifePercent == 255 {
                return (None, false);
            }
            let pct = status.BatteryLifePercent.min(100);
            let charging = status.ACLineStatus == 1 || (status.BatteryFlag & 8) != 0;
            return (Some(pct), charging);
        }
    }
    (None, false)
}

fn sample_net_totals() -> Option<(u64, u64)> {
    unsafe {
        let mut table_ptr: *mut MIB_IF_TABLE2 = std::ptr::null_mut();
        if GetIfTable2(&mut table_ptr) != ERROR_SUCCESS || table_ptr.is_null() {
            return None;
        }
        let table = &*table_ptr;
        let count = table.NumEntries as usize;
        let rows = std::slice::from_raw_parts(table.Table.as_ptr(), count);

        let mut hw_in = 0u64;
        let mut hw_out = 0u64;
        let mut hw_count = 0usize;
        let mut fallback_in = 0u64;
        let mut fallback_out = 0u64;

        for row in rows {
            if row.OperStatus != IfOperStatusUp || row.Type == IF_TYPE_SOFTWARE_LOOPBACK {
                continue;
            }
            let flags = row.InterfaceAndOperStatusFlags._bitfield;
            let is_hw = (flags & 0x01) != 0;
            let is_filter = (flags & 0x02) != 0;
            if is_filter {
                continue;
            }
            fallback_in = fallback_in.saturating_add(row.InOctets);
            fallback_out = fallback_out.saturating_add(row.OutOctets);
            if is_hw {
                hw_count += 1;
                hw_in = hw_in.saturating_add(row.InOctets);
                hw_out = hw_out.saturating_add(row.OutOctets);
            }
        }

        FreeMibTable(table_ptr as *const _);
        if hw_count > 0 {
            Some((hw_in, hw_out))
        } else {
            Some((fallback_in, fallback_out))
        }
    }
}

#[derive(Clone, Debug)]
struct PrimaryGpuInfo {
    total_vram_bytes: u64,
    luid_token: String,
}

fn detect_primary_gpu() -> Option<PrimaryGpuInfo> {
    unsafe {
        let factory: IDXGIFactory1 = CreateDXGIFactory1().ok()?;
        let mut best: Option<PrimaryGpuInfo> = None;
        let mut idx = 0u32;
        while let Ok(adapter) = factory.EnumAdapters1(idx) {
            idx += 1;
            if let Ok(desc) = adapter.GetDesc1() {
                if (desc.Flags & DXGI_ADAPTER_FLAG_SOFTWARE.0 as u32) != 0 {
                    continue;
                }
                let vram = desc.DedicatedVideoMemory as u64;
                let replace = match &best {
                    None => true,
                    Some(prev) => vram > prev.total_vram_bytes,
                };
                if replace {
                    let luid = desc.AdapterLuid;
                    let luid_token =
                        format!("luid_0x{:08x}_0x{:08x}", luid.HighPart as u32, luid.LowPart);
                    best = Some(PrimaryGpuInfo {
                        total_vram_bytes: vram,
                        luid_token,
                    });
                }
            }
        }
        best
    }
}

struct PdhSession {
    query: isize,
    disk_read: Option<isize>,
    disk_write: Option<isize>,
    gpu_engine: Option<isize>,
    gpu_vram: Option<isize>,
}

impl PdhSession {
    fn open() -> Option<Self> {
        unsafe {
            let mut query: isize = 0;
            if PdhOpenQueryW(PCWSTR::null(), 0, &mut query) != 0 || query == 0 {
                return None;
            }
            let add = |path: &str| -> Option<isize> {
                let w = to_wide(path);
                let mut counter: isize = 0;
                if PdhAddEnglishCounterW(query, PCWSTR(w.as_ptr()), 0, &mut counter) == 0
                    && counter != 0
                {
                    Some(counter)
                } else {
                    None
                }
            };
            let disk_read = add(r"\PhysicalDisk(_Total)\Disk Read Bytes/sec");
            let disk_write = add(r"\PhysicalDisk(_Total)\Disk Write Bytes/sec");
            let gpu_engine = add(r"\GPU Engine(*)\Utilization Percentage");
            let gpu_vram = add(r"\GPU Adapter Memory(*)\Dedicated Usage");
            let _ = PdhCollectQueryData(query);
            Some(Self {
                query,
                disk_read,
                disk_write,
                gpu_engine,
                gpu_vram,
            })
        }
    }

    fn collect(&self) -> bool {
        unsafe { PdhCollectQueryData(self.query) == 0 }
    }

    fn read_scalar_f64(counter: Option<isize>) -> Option<f64> {
        let c = counter?;
        unsafe {
            let mut val = PDH_FMT_COUNTERVALUE::default();
            if PdhGetFormattedCounterValue(c, PDH_FMT_DOUBLE, None, &mut val) == 0 {
                let v = val.Anonymous.doubleValue;
                if v.is_finite() && v >= 0.0 {
                    return Some(v);
                }
            }
        }
        None
    }

    fn read_array_f64(counter: Option<isize>) -> Vec<(String, f64)> {
        let Some(c) = counter else {
            return Vec::new();
        };
        unsafe {
            let mut buf_size: u32 = 0;
            let mut item_count: u32 = 0;
            let status = PdhGetFormattedCounterArrayW(
                c,
                PDH_FMT_DOUBLE,
                &mut buf_size,
                &mut item_count,
                None,
            );
            if status != PDH_MORE_DATA || buf_size == 0 || item_count == 0 {
                return Vec::new();
            }
            let elem_size = std::mem::size_of::<PDH_FMT_COUNTERVALUE_ITEM_W>().max(1);
            let mut cap = (buf_size as usize + elem_size - 1) / elem_size + 16;
            let mut buf: Vec<PDH_FMT_COUNTERVALUE_ITEM_W> = vec![std::mem::zeroed(); cap];
            buf_size = (buf.len() * elem_size) as u32;
            let mut status2 = PdhGetFormattedCounterArrayW(
                c,
                PDH_FMT_DOUBLE,
                &mut buf_size,
                &mut item_count,
                Some(buf.as_mut_ptr()),
            );
            if status2 == PDH_MORE_DATA && buf_size > 0 {
                cap = (buf_size as usize + elem_size - 1) / elem_size + 16;
                buf = vec![std::mem::zeroed(); cap];
                buf_size = (buf.len() * elem_size) as u32;
                status2 = PdhGetFormattedCounterArrayW(
                    c,
                    PDH_FMT_DOUBLE,
                    &mut buf_size,
                    &mut item_count,
                    Some(buf.as_mut_ptr()),
                );
            }
            if status2 != 0 {
                return Vec::new();
            }
            let mut out = Vec::with_capacity(item_count as usize);
            for item in buf.iter().take(item_count as usize) {
                if item.FmtValue.CStatus != 0 {
                    continue;
                }
                let val = item.FmtValue.Anonymous.doubleValue;
                if !val.is_finite() || val < 0.0 {
                    continue;
                }
                let name = if item.szName.is_null() {
                    String::new()
                } else {
                    item.szName.to_string().unwrap_or_default().to_lowercase()
                };
                out.push((name, val));
            }
            out
        }
    }

    fn sample_disk_io(&self) -> (f32, f32) {
        let r = Self::read_scalar_f64(self.disk_read).unwrap_or(0.0) / BYTES_PER_MB;
        let w = Self::read_scalar_f64(self.disk_write).unwrap_or(0.0) / BYTES_PER_MB;
        (r.max(0.0) as f32, w.max(0.0) as f32)
    }

    fn sample_gpu_pct(&self, primary_luid: Option<&str>) -> Option<f32> {
        let items = Self::read_array_f64(self.gpu_engine);
        if items.is_empty() {
            return None;
        }
        let has_primary = primary_luid
            .map(|tok| items.iter().any(|(name, _)| name.contains(tok)))
            .unwrap_or(false);

        let mut by_engine: HashMap<String, f64> = HashMap::new();
        for (name, val) in &items {
            if has_primary {
                if let Some(tok) = primary_luid {
                    if !name.contains(tok) {
                        continue;
                    }
                }
            }
            let eng = name
                .split("engtype_")
                .nth(1)
                .unwrap_or("other")
                .to_string();
            *by_engine.entry(eng).or_insert(0.0) += *val;
        }
        let max_pct = by_engine
            .values()
            .copied()
            .fold(0.0f64, f64::max)
            .clamp(0.0, 100.0);
        Some(max_pct as f32)
    }

    fn sample_vram_used_bytes(&self, primary_luid: Option<&str>) -> Option<u64> {
        let items = Self::read_array_f64(self.gpu_vram);
        if items.is_empty() {
            return None;
        }
        if let Some(tok) = primary_luid {
            if let Some((_, val)) = items.iter().find(|(name, _)| name.contains(tok)) {
                return Some((*val).max(0.0) as u64);
            }
        }
        items
            .iter()
            .map(|(_, v)| (*v).max(0.0) as u64)
            .max()
    }
}

impl Drop for PdhSession {
    fn drop(&mut self) {
        if self.query != 0 {
            unsafe {
                let _ = PdhCloseQuery(self.query);
            }
        }
    }
}

struct SamplerState {
    pdh: Option<PdhSession>,
    primary_gpu: Option<PrimaryGpuInfo>,
    prev_cpu: Option<(u64, u64, u64)>,
    prev_net: Option<(u64, u64, Instant)>,
}

impl SamplerState {
    fn new() -> Self {
        Self {
            pdh: PdhSession::open(),
            primary_gpu: detect_primary_gpu(),
            prev_cpu: sample_cpu_times(),
            prev_net: sample_net_totals().map(|(i, o)| (i, o, Instant::now())),
        }
    }

    fn sample(&mut self, disk_letter: &str) -> SysMetricsPayload {
        // CPU %
        let mut cpu_pct = 0.0f32;
        if let Some(cur) = sample_cpu_times() {
            if let Some(prev) = self.prev_cpu {
                let d_idle = cur.0.saturating_sub(prev.0);
                let d_kernel = cur.1.saturating_sub(prev.1);
                let d_user = cur.2.saturating_sub(prev.2);
                let total = d_kernel.saturating_add(d_user);
                if total > 0 {
                    let busy = total.saturating_sub(d_idle);
                    cpu_pct = ((busy as f64 / total as f64) * 100.0).clamp(0.0, 100.0) as f32;
                }
            }
            self.prev_cpu = Some(cur);
        }

        // RAM
        let (ram_pct, ram_used_gb, ram_total_gb) = sample_ram();

        // PDH counters (GPU %, VRAM used, Disk R/W)
        let primary_luid = self.primary_gpu.as_ref().map(|g| g.luid_token.as_str());
        let (gpu_pct, vram_used_bytes, disk_read_mbs, disk_write_mbs) =
            if let Some(pdh) = &self.pdh {
                if pdh.collect() {
                    let (r, w) = pdh.sample_disk_io();
                    (
                        pdh.sample_gpu_pct(primary_luid),
                        pdh.sample_vram_used_bytes(primary_luid),
                        r,
                        w,
                    )
                } else {
                    (None, None, 0.0, 0.0)
                }
            } else {
                (None, None, 0.0, 0.0)
            };

        let (vram_pct, vram_used_gb, vram_total_gb) =
            match (vram_used_bytes, self.primary_gpu.as_ref()) {
                (Some(used), Some(gpu)) if gpu.total_vram_bytes > 0 => {
                    let total = gpu.total_vram_bytes as f64;
                    let u = used as f64;
                    (
                        Some(((u / total) * 100.0).clamp(0.0, 100.0) as f32),
                        Some((u / BYTES_PER_GB) as f32),
                        Some((total / BYTES_PER_GB) as f32),
                    )
                }
                (Some(used), _) => (None, Some((used as f64 / BYTES_PER_GB) as f32), None),
                _ => (None, None, None),
            };

        // Disk space
        let drive = normalize_drive(disk_letter);
        let (disk_used_pct, disk_free_gb, disk_total_gb) = sample_disk_space(&drive);

        // Network RX / TX
        let mut net_down_kbs = 0.0f32;
        let mut net_up_kbs = 0.0f32;
        let now = Instant::now();
        if let Some((cur_in, cur_out)) = sample_net_totals() {
            if let Some((prev_in, prev_out, prev_at)) = self.prev_net {
                let dt = now.duration_since(prev_at).as_secs_f64();
                if dt >= 0.05 {
                    let d_in = cur_in.saturating_sub(prev_in) as f64;
                    let d_out = cur_out.saturating_sub(prev_out) as f64;
                    net_down_kbs = ((d_in / dt) / BYTES_PER_KB).max(0.0) as f32;
                    net_up_kbs = ((d_out / dt) / BYTES_PER_KB).max(0.0) as f32;
                }
            }
            self.prev_net = Some((cur_in, cur_out, now));
        }

        // Battery & Uptime
        let (battery_pct, battery_charging) = sample_battery();
        let uptime_sec = unsafe { GetTickCount64() } / 1000;

        SysMetricsPayload {
            cpu_pct,
            ram_pct,
            ram_used_gb,
            ram_total_gb,
            gpu_pct,
            vram_pct,
            vram_used_gb,
            vram_total_gb,
            disk_read_mbs,
            disk_write_mbs,
            disk_letter: drive,
            disk_used_pct,
            disk_free_gb,
            disk_total_gb,
            net_down_kbs,
            net_up_kbs,
            battery_pct,
            battery_charging,
            uptime_sec,
        }
    }
}

pub fn spawn_sys_metrics_monitor(
    bus: EventBus,
    settings: Arc<Mutex<AppSettings>>,
    preview_active: Arc<AtomicBool>,
    force_emit: Arc<AtomicBool>,
) {
    std::thread::spawn(move || {
        let mut sampler: Option<SamplerState> = None;
        let mut next_emit = Instant::now();
        let mut last_disk = String::new();

        loop {
            let (enabled, interval_sec, disk_letter) = {
                let s = settings.lock().unwrap();
                (
                    s.sys_monitor_enabled,
                    s.sys_monitor_interval_sec.clamp(1, 5),
                    s.sys_monitor_disk.clone(),
                )
            };
            let active = enabled || preview_active.load(Ordering::Relaxed);

            if !active {
                if sampler.is_some() {
                    sampler = None;
                }
                force_emit.store(false, Ordering::Relaxed);
                std::thread::sleep(Duration::from_millis(250));
                continue;
            }

            if sampler.is_none() {
                // Initialize baseline counters, wait briefly so first delta is real
                force_emit.store(false, Ordering::Relaxed);
                sampler = Some(SamplerState::new());
                std::thread::sleep(Duration::from_millis(300));
                if let Some(st) = sampler.as_mut() {
                    let payload = st.sample(&disk_letter);
                    bus.send(AppEvent::SysMetrics(payload));
                }
                last_disk = disk_letter;
                next_emit = Instant::now() + Duration::from_secs(interval_sec as u64);
                continue;
            }

            let now = Instant::now();
            let forced = force_emit.swap(false, Ordering::Relaxed);
            if now >= next_emit || disk_letter != last_disk || forced {
                if let Some(st) = sampler.as_mut() {
                    let payload = st.sample(&disk_letter);
                    bus.send(AppEvent::SysMetrics(payload));
                }
                last_disk = disk_letter;
                next_emit = Instant::now() + Duration::from_secs(interval_sec as u64);
            } else {
                // Sleep in short slices so toggling off or changing interval responds fast
                let remaining = next_emit.saturating_duration_since(now);
                let step = remaining.min(Duration::from_millis(200));
                std::thread::sleep(step);
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn samples_real_system_metrics() {
        let drives = list_local_drives();
        assert!(!drives.is_empty(), "expected at least one local drive");

        let mut sampler = SamplerState::new();
        std::thread::sleep(Duration::from_millis(350));
        let m = sampler.sample(&drives[0]);

        println!("drives={drives:?}");
        println!("sample={m:#?}");

        assert!((0.0..=100.0).contains(&m.cpu_pct));
        assert!(m.ram_total_gb > 0.5);
        assert!((0.0..=100.0).contains(&m.ram_pct));
        assert!(m.disk_total_gb.unwrap_or(0.0) > 0.5);
        assert!(m.uptime_sec > 0);
        if let Some(gpu) = m.gpu_pct {
            assert!((0.0..=100.0).contains(&gpu));
        }
        if let Some(vram) = m.vram_pct {
            assert!((0.0..=100.0).contains(&vram));
        }
    }
}

