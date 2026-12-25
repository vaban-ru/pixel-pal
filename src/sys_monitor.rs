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

#[derive(Clone, Debug, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct DiskSpaceMetric {
    pub letter: String,
    pub used_pct: Option<f32>,
    pub free_gb: Option<f32>,
    pub total_gb: Option<f32>,
}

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
    pub disks: Vec<DiskSpaceMetric>,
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
    has_disk_io: bool,
    has_gpu: bool,
    has_vram: bool,
    disk_read: Option<isize>,
    disk_write: Option<isize>,
    /// Filtered GPU Engine counters (3D, VideoDecode, Compute scoped to primary adapter LUID when known),
    /// cutting PDH instance arrays from 1,200+ (~3.6 MB) down to ~60 instances (~180 KB).
    gpu_engines: Vec<isize>,
    gpu_luid_scoped: bool,
    gpu_uses_unfiltered_fallback: bool,
    empty_gpu_polls: u32,
    /// System-wide Dedicated VRAM counter (`\GPU Adapter Memory(*{luid}*)\Dedicated Usage`,
    /// with `\GPU Adapter Memory(*)\Dedicated Usage` fallback); only 1–4 adapter instances (< 1 KB).
    gpu_vram: Option<isize>,
    vram_luid_scoped: bool,
    empty_vram_polls: u32,
    opened_at: Instant,
    /// Reused scratch buffer for `PdhGetFormattedCounterArrayW` (zero per-second heap churn).
    array_scratch: Vec<PDH_FMT_COUNTERVALUE_ITEM_W>,
    /// Reused map only used if unfiltered fallback counter is active.
    gpu_engine_totals: HashMap<String, f64>,
}

impl PdhSession {
    fn open(
        want_disk_io: bool,
        want_gpu: bool,
        want_vram: bool,
        primary_luid: Option<&str>,
    ) -> Option<Self> {
        let luid = primary_luid.filter(|s| !s.is_empty());
        Self::open_internal(want_disk_io, want_gpu, want_vram, luid, luid, false)
    }

    fn open_unfiltered_gpu(
        want_disk_io: bool,
        want_gpu: bool,
        want_vram: bool,
        vram_luid: Option<&str>,
    ) -> Option<Self> {
        let vluid = vram_luid.filter(|s| !s.is_empty());
        Self::open_internal(want_disk_io, want_gpu, want_vram, None, vluid, true)
    }

    unsafe fn counter_definitely_empty(counter: isize) -> bool {
        const PDH_NO_DATA: u32 = 0x8000_07D5;
        let mut buf_size: u32 = 0;
        let mut item_count: u32 = 0;
        let status = PdhGetFormattedCounterArrayW(
            counter,
            PDH_FMT_DOUBLE,
            &mut buf_size,
            &mut item_count,
            None,
        );
        status == PDH_NO_DATA || ((status == 0 || status == PDH_MORE_DATA) && item_count == 0)
    }

    fn open_internal(
        want_disk_io: bool,
        want_gpu: bool,
        want_vram: bool,
        gpu_luid: Option<&str>,
        vram_luid: Option<&str>,
        force_unfiltered_gpu: bool,
    ) -> Option<Self> {
        if !want_disk_io && !want_gpu && !want_vram {
            return None;
        }
        let gpu_luid = gpu_luid.filter(|s| !s.is_empty());
        let vram_luid = vram_luid.filter(|s| !s.is_empty());
        unsafe {
            let mut query: isize = 0;
            if PdhOpenQueryW(PCWSTR::null(), 0, &mut query) != 0 || query == 0 {
                return None;
            }
            let add = |q: isize, path: &str| -> Option<isize> {
                let w = to_wide(path);
                let mut counter: isize = 0;
                if PdhAddEnglishCounterW(q, PCWSTR(w.as_ptr()), 0, &mut counter) == 0
                    && counter != 0
                {
                    Some(counter)
                } else {
                    None
                }
            };
            let disk_read = if want_disk_io {
                add(query, r"\PhysicalDisk(_Total)\Disk Read Bytes/sec")
            } else {
                None
            };
            let disk_write = if want_disk_io {
                add(query, r"\PhysicalDisk(_Total)\Disk Write Bytes/sec")
            } else {
                None
            };
            let mut gpu_engines = Vec::new();
            let mut gpu_luid_scoped = false;
            let mut gpu_uses_unfiltered_fallback = false;
            if want_gpu {
                if force_unfiltered_gpu {
                    if let Some(c) = add(query, r"\GPU Engine(*)\Utilization Percentage") {
                        gpu_engines.push(c);
                        gpu_uses_unfiltered_fallback = true;
                    }
                } else {
                    let patterns: [String; 3] = if let Some(luid) = gpu_luid {
                        gpu_luid_scoped = true;
                        [
                            format!(r"\GPU Engine(*{luid}*engtype_3D*)\Utilization Percentage"),
                            format!(
                                r"\GPU Engine(*{luid}*engtype_VideoDecode*)\Utilization Percentage"
                            ),
                            format!(r"\GPU Engine(*{luid}*engtype_Compute*)\Utilization Percentage"),
                        ]
                    } else {
                        [
                            r"\GPU Engine(*engtype_3D*)\Utilization Percentage".to_string(),
                            r"\GPU Engine(*engtype_VideoDecode*)\Utilization Percentage".to_string(),
                            r"\GPU Engine(*engtype_Compute*)\Utilization Percentage".to_string(),
                        ]
                    };
                    for pat in &patterns {
                        if let Some(c) = add(query, pat) {
                            gpu_engines.push(c);
                        }
                    }
                    if gpu_engines.is_empty() {
                        gpu_luid_scoped = false;
                        if let Some(c) = add(query, r"\GPU Engine(*)\Utilization Percentage") {
                            gpu_engines.push(c);
                            gpu_uses_unfiltered_fallback = true;
                        }
                    }
                }
            }
            let mut gpu_vram = None;
            let mut vram_luid_scoped = false;
            if want_vram {
                if let Some(luid) = vram_luid {
                    let pat = format!(r"\GPU Adapter Memory(*{luid}*)\Dedicated Usage");
                    if let Some(c) = add(query, &pat) {
                        gpu_vram = Some(c);
                        vram_luid_scoped = true;
                    }
                }
                if gpu_vram.is_none() {
                    gpu_vram = add(query, r"\GPU Adapter Memory(*)\Dedicated Usage");
                    vram_luid_scoped = false;
                }
            }
            let _ = PdhCollectQueryData(query);

            // Verify LUID-filtered wildcards actually expand to >0 instances; if counters
            // definitively report 0 instances (e.g. hybrid GPU / driver LUID mismatch), immediately
            // fall back to non-LUID wildcards.
            let gpu_empty = want_gpu
                && gpu_luid_scoped
                && !gpu_engines.is_empty()
                && gpu_engines
                    .iter()
                    .all(|&c| Self::counter_definitely_empty(c));
            let vram_empty = want_vram
                && vram_luid_scoped
                && gpu_vram.is_some_and(|c| Self::counter_definitely_empty(c));
            if gpu_empty || vram_empty {
                let _ = PdhCloseQuery(query);
                return Self::open_internal(
                    want_disk_io,
                    want_gpu,
                    want_vram,
                    if gpu_empty { None } else { gpu_luid },
                    if vram_empty { None } else { vram_luid },
                    force_unfiltered_gpu,
                );
            }

            Some(Self {
                query,
                has_disk_io: want_disk_io,
                has_gpu: want_gpu,
                has_vram: want_vram,
                disk_read,
                disk_write,
                gpu_engines,
                gpu_luid_scoped,
                gpu_uses_unfiltered_fallback,
                empty_gpu_polls: 0,
                gpu_vram,
                vram_luid_scoped,
                empty_vram_polls: 0,
                opened_at: Instant::now(),
                array_scratch: Vec::new(),
                gpu_engine_totals: HashMap::new(),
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

    fn sample_disk_io(&self) -> (f32, f32) {
        let r = Self::read_scalar_f64(self.disk_read).unwrap_or(0.0) / BYTES_PER_MB;
        let w = Self::read_scalar_f64(self.disk_write).unwrap_or(0.0) / BYTES_PER_MB;
        (r.max(0.0) as f32, w.max(0.0) as f32)
    }

    unsafe fn read_counter_array(&mut self, c: isize) -> usize {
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
            return 0;
        }
        let elem_size = std::mem::size_of::<PDH_FMT_COUNTERVALUE_ITEM_W>().max(1);
        let mut needed = (buf_size as usize).div_ceil(elem_size) + 16;
        if self.array_scratch.capacity() > needed.saturating_mul(4)
            && self.array_scratch.capacity() > 128
        {
            self.array_scratch.truncate(needed);
            self.array_scratch.shrink_to_fit();
        }
        if self.array_scratch.len() < needed {
            self.array_scratch.resize(needed, std::mem::zeroed());
        }
        buf_size = (self.array_scratch.len() * elem_size) as u32;
        let mut status2 = PdhGetFormattedCounterArrayW(
            c,
            PDH_FMT_DOUBLE,
            &mut buf_size,
            &mut item_count,
            Some(self.array_scratch.as_mut_ptr()),
        );
        if status2 == PDH_MORE_DATA && buf_size > 0 {
            needed = (buf_size as usize).div_ceil(elem_size) + 16;
            self.array_scratch.resize(needed, std::mem::zeroed());
            buf_size = (self.array_scratch.len() * elem_size) as u32;
            status2 = PdhGetFormattedCounterArrayW(
                c,
                PDH_FMT_DOUBLE,
                &mut buf_size,
                &mut item_count,
                Some(self.array_scratch.as_mut_ptr()),
            );
        }
        if status2 != 0 || item_count == 0 {
            return 0;
        }
        (item_count as usize).min(self.array_scratch.len())
    }

    fn sample_gpu_pct(&mut self, primary_luid: Option<&str>) -> Option<f32> {
        if self.gpu_engines.is_empty() {
            return None;
        }
        unsafe {
            if !self.gpu_uses_unfiltered_fallback {
                let mut total_items_seen = 0usize;
                let mut any_valid = false;
                let mut max_engine_pct = 0.0f64;
                let counters = self.gpu_engines.clone();
                for c in counters {
                    let count = self.read_counter_array(c);
                    total_items_seen += count;
                    if count == 0 {
                        continue;
                    }
                    let mut engine_sum = 0.0f64;
                    let mut engine_valid = false;
                    for item in &self.array_scratch[..count] {
                        // Accept both PDH_CSTATUS_VALID_DATA (0x0) and PDH_CSTATUS_NEW_DATA (0x1).
                        if item.FmtValue.CStatus > 1 {
                            continue;
                        }
                        let val = item.FmtValue.Anonymous.doubleValue;
                        if val.is_finite() && val >= 0.0 {
                            engine_sum += val;
                            engine_valid = true;
                        }
                    }
                    if engine_valid {
                        any_valid = true;
                        if engine_sum > max_engine_pct {
                            max_engine_pct = engine_sum;
                        }
                    }
                }
                if total_items_seen == 0 {
                    self.empty_gpu_polls = self.empty_gpu_polls.saturating_add(1);
                } else {
                    self.empty_gpu_polls = 0;
                }
                return if any_valid {
                    Some(max_engine_pct.clamp(0.0, 100.0) as f32)
                } else {
                    None
                };
            }

            let c = self.gpu_engines[0];
            let count = self.read_counter_array(c);
            if count == 0 {
                self.empty_gpu_polls = self.empty_gpu_polls.saturating_add(1);
                return None;
            }
            self.empty_gpu_polls = 0;
            let items = &self.array_scratch[..count];
            let has_primary = primary_luid
                .map(|tok| {
                    items.iter().any(|item| {
                        item.FmtValue.CStatus <= 1
                            && !item.szName.is_null()
                            && item
                                .szName
                                .to_string()
                                .unwrap_or_default()
                                .to_lowercase()
                                .contains(tok)
                    })
                })
                .unwrap_or(false);

            self.gpu_engine_totals.clear();
            let mut any_valid = false;
            for item in items {
                if item.FmtValue.CStatus > 1 {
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
                if has_primary {
                    if let Some(tok) = primary_luid {
                        if !name.contains(tok) {
                            continue;
                        }
                    }
                }
                any_valid = true;
                let eng = name.split("engtype_").nth(1).unwrap_or("other");
                if let Some(total) = self.gpu_engine_totals.get_mut(eng) {
                    *total += val;
                } else {
                    self.gpu_engine_totals.insert(eng.to_string(), val);
                }
            }
            if !any_valid {
                return None;
            }
            let max_pct = self
                .gpu_engine_totals
                .values()
                .copied()
                .fold(0.0f64, f64::max)
                .clamp(0.0, 100.0);
            Some(max_pct as f32)
        }
    }

    fn sample_vram_bytes(&mut self, primary_luid: Option<&str>) -> Option<u64> {
        let c = self.gpu_vram?;
        unsafe {
            let count = self.read_counter_array(c);
            if count == 0 {
                self.empty_vram_polls = self.empty_vram_polls.saturating_add(1);
                return None;
            }
            self.empty_vram_polls = 0;
            let items = &self.array_scratch[..count];
            let luid_filter = primary_luid.filter(|s| !s.is_empty());
            let mut luid_matched: Option<u64> = None;
            let mut fallback_max: Option<u64> = None;
            for item in items {
                if item.FmtValue.CStatus > 1 {
                    continue;
                }
                let val = item.FmtValue.Anonymous.doubleValue;
                if !val.is_finite() || val < 0.0 {
                    continue;
                }
                let bytes = val as u64;
                fallback_max = Some(fallback_max.map_or(bytes, |m| m.max(bytes)));
                if let Some(tok) = luid_filter {
                    if !item.szName.is_null() {
                        let name = item.szName.to_string().unwrap_or_default().to_lowercase();
                        if name.contains(tok) {
                            luid_matched = Some(luid_matched.map_or(bytes, |m| m.max(bytes)));
                        }
                    }
                }
            }
            luid_matched.or(fallback_max)
        }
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
    gpu_probed: bool,
    prev_cpu: Option<(u64, u64, u64)>,
    prev_net: Option<(u64, u64, Instant)>,
}

impl SamplerState {
    fn new(want_disk_io: bool, want_gpu: bool, want_vram: bool) -> Self {
        let gpu_probed = want_gpu || want_vram;
        let primary_gpu = if gpu_probed {
            detect_primary_gpu()
        } else {
            None
        };
        let luid = primary_gpu.as_ref().map(|g| g.luid_token.as_str());
        Self {
            pdh: PdhSession::open(want_disk_io, want_gpu, want_vram, luid),
            primary_gpu,
            gpu_probed,
            prev_cpu: sample_cpu_times(),
            prev_net: sample_net_totals().map(|(i, o)| (i, o, Instant::now())),
        }
    }

    fn sync_pdh(&mut self, want_disk_io: bool, want_gpu: bool, want_vram: bool) {
        let matches = match &self.pdh {
            Some(p) => {
                p.has_disk_io == want_disk_io && p.has_gpu == want_gpu && p.has_vram == want_vram
            }
            None => !want_disk_io && !want_gpu && !want_vram,
        };
        if !matches {
            let had_gpu = self.pdh.as_ref().is_some_and(|p| p.has_gpu);
            let had_vram = self.pdh.as_ref().is_some_and(|p| p.has_vram);
            let luid = self.primary_gpu.as_ref().map(|g| g.luid_token.as_str());
            self.pdh = PdhSession::open(want_disk_io, want_gpu, want_vram, luid);
            if (had_gpu && !want_gpu) || (had_vram && !want_vram) {
                crate::win_monitor::trim_process_memory();
            }
        }
    }

    #[cfg(test)]
    fn sample(&mut self, disk_letters: &[String]) -> SysMetricsPayload {
        self.sample_with_flags(disk_letters, true, true, true)
    }

    fn sample_with_flags(
        &mut self,
        disk_letters: &[String],
        want_gpu: bool,
        want_vram: bool,
        want_disk_io: bool,
    ) -> SysMetricsPayload {
        // Lazy DXGI enumeration FIRST so PDH GPU & VRAM counters can filter by primary adapter LUID!
        if (want_gpu || want_vram) && !self.gpu_probed {
            self.gpu_probed = true;
            self.primary_gpu = detect_primary_gpu();
        }
        self.sync_pdh(want_disk_io, want_gpu, want_vram);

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

        // PDH counters (lazy: ONLY GPU engine / Dedicated VRAM / Disk IO if requested; auto-reopen on sleep/resume/TDR)
        let primary_luid = self.primary_gpu.as_ref().map(|g| g.luid_token.as_str());
        let mut pdh_failed = false;
        let (gpu_pct, vram_used_bytes, disk_read_mbs, disk_write_mbs) =
            if let Some(pdh) = self.pdh.as_mut() {
                if pdh.collect() {
                    let (r, w) = if want_disk_io {
                        pdh.sample_disk_io()
                    } else {
                        (0.0, 0.0)
                    };
                    let g = if want_gpu {
                        pdh.sample_gpu_pct(primary_luid)
                    } else {
                        None
                    };
                    let v = if want_vram {
                        pdh.sample_vram_bytes(primary_luid)
                    } else {
                        None
                    };
                    (g, v, r, w)
                } else {
                    pdh_failed = true;
                    (None, None, 0.0, 0.0)
                }
            } else {
                (None, None, 0.0, 0.0)
            };
        if pdh_failed {
            if want_gpu || want_vram {
                self.primary_gpu = detect_primary_gpu();
            }
            let refreshed_luid = self.primary_gpu.as_ref().map(|g| g.luid_token.as_str());
            self.pdh = PdhSession::open(want_disk_io, want_gpu, want_vram, refreshed_luid);
        } else {
            let mut reopened = false;
            if want_gpu {
                enum GpuReopen {
                    None,
                    FallbackUnscoped,
                    FallbackUnfiltered,
                    ReprobeAdapter,
                }
                let action = match self.pdh.as_ref() {
                    Some(pdh) if pdh.gpu_luid_scoped && pdh.empty_gpu_polls >= 1 => {
                        GpuReopen::FallbackUnscoped
                    }
                    Some(pdh)
                        if !pdh.gpu_luid_scoped
                            && !pdh.gpu_uses_unfiltered_fallback
                            && pdh.empty_gpu_polls >= 2 =>
                    {
                        GpuReopen::FallbackUnfiltered
                    }
                    Some(pdh)
                        if gpu_pct.is_none()
                            && pdh.opened_at.elapsed() >= Duration::from_secs(60) =>
                    {
                        GpuReopen::ReprobeAdapter
                    }
                    _ => GpuReopen::None,
                };
                match action {
                    GpuReopen::FallbackUnscoped => {
                        let prev_luid = self.primary_gpu.as_ref().map(|g| g.luid_token.clone());
                        self.primary_gpu = detect_primary_gpu();
                        let new_luid = self.primary_gpu.as_ref().map(|g| g.luid_token.as_str());
                        if new_luid.is_some() && new_luid != prev_luid.as_deref() {
                            self.pdh = PdhSession::open(want_disk_io, want_gpu, want_vram, new_luid);
                        } else {
                            self.pdh = PdhSession::open_internal(
                                want_disk_io,
                                want_gpu,
                                want_vram,
                                None,
                                new_luid,
                                false,
                            );
                        }
                        reopened = true;
                    }
                    GpuReopen::FallbackUnfiltered => {
                        let vluid = self.primary_gpu.as_ref().map(|g| g.luid_token.as_str());
                        self.pdh =
                            PdhSession::open_unfiltered_gpu(want_disk_io, want_gpu, want_vram, vluid);
                        reopened = true;
                    }
                    GpuReopen::ReprobeAdapter => {
                        self.primary_gpu = detect_primary_gpu();
                        let new_luid = self.primary_gpu.as_ref().map(|g| g.luid_token.as_str());
                        self.pdh = PdhSession::open(want_disk_io, want_gpu, want_vram, new_luid);
                        reopened = true;
                    }
                    GpuReopen::None => {}
                }
            }
            if !reopened && want_vram {
                let fallback_vram = self
                    .pdh
                    .as_ref()
                    .is_some_and(|pdh| pdh.vram_luid_scoped && pdh.empty_vram_polls >= 1);
                if fallback_vram {
                    let gpu_unfiltered = self
                        .pdh
                        .as_ref()
                        .is_some_and(|pdh| pdh.gpu_uses_unfiltered_fallback);
                    let gpu_luid = if self.pdh.as_ref().is_some_and(|pdh| pdh.gpu_luid_scoped) {
                        self.primary_gpu.as_ref().map(|g| g.luid_token.as_str())
                    } else {
                        None
                    };
                    self.pdh = PdhSession::open_internal(
                        want_disk_io,
                        want_gpu,
                        want_vram,
                        gpu_luid,
                        None,
                        gpu_unfiltered,
                    );
                }
            }
        }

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

        // Disk space (one entry per selected drive, deduplicated)
        let mut norm_drives: Vec<String> = Vec::new();
        for raw in disk_letters {
            let d = normalize_drive(raw);
            if !norm_drives.contains(&d) {
                norm_drives.push(d);
            }
        }
        if norm_drives.is_empty() {
            norm_drives.push(normalize_drive(""));
        }
        let disks: Vec<DiskSpaceMetric> = norm_drives
            .iter()
            .map(|drive| {
                let (used_pct, free_gb, total_gb) = sample_disk_space(drive);
                DiskSpaceMetric {
                    letter: drive.clone(),
                    used_pct,
                    free_gb,
                    total_gb,
                }
            })
            .collect();
        let primary_disk = disks.first().cloned().unwrap_or(DiskSpaceMetric {
            letter: normalize_drive(""),
            used_pct: None,
            free_gb: None,
            total_gb: None,
        });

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
            disk_letter: primary_disk.letter,
            disk_used_pct: primary_disk.used_pct,
            disk_free_gb: primary_disk.free_gb,
            disk_total_gb: primary_disk.total_gb,
            disks,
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
    let _ = std::thread::Builder::new()
        .name("sys-metrics".into())
        .stack_size(256 * 1024)
        .spawn(move || {
            let mut sampler: Option<SamplerState> = None;
            let mut next_emit = Instant::now();
            let mut last_disks: Vec<String> = Vec::new();

            loop {
                let (enabled, interval_sec, disk_letters, want_gpu, want_vram, want_disk_io) = {
                    let s = settings.lock().unwrap();
                    let m = &s.sys_monitor_metrics;
                    (
                        s.sys_monitor_enabled,
                        s.sys_monitor_interval_sec.clamp(1, 5),
                        s.effective_sys_monitor_disks(),
                        m.gpu,
                        m.vram,
                        m.disk_io,
                    )
                };
                let preview = preview_active.load(Ordering::Relaxed);
                let forced_flag = force_emit.load(Ordering::Relaxed);
                let active = enabled || preview || forced_flag;

                if !active {
                    if sampler.is_some() {
                        sampler = None;
                        crate::win_monitor::trim_process_memory();
                    }
                    force_emit.store(false, Ordering::Relaxed);
                    std::thread::sleep(Duration::from_millis(600));
                    continue;
                }

                // In preview mode, sample all metrics shown in the settings preview.
                let eff_gpu = want_gpu || preview;
                let eff_vram = want_vram || preview;
                let eff_disk_io = want_disk_io || preview;

                if sampler.is_none() {
                    // Initialize baseline counters, wait briefly so first delta is real
                    force_emit.store(false, Ordering::Relaxed);
                    sampler = Some(SamplerState::new(eff_disk_io, eff_gpu, eff_vram));
                    std::thread::sleep(Duration::from_millis(300));
                    if let Some(st) = sampler.as_mut() {
                        let payload =
                            st.sample_with_flags(&disk_letters, eff_gpu, eff_vram, eff_disk_io);
                        bus.send(AppEvent::SysMetrics(payload));
                    }
                    last_disks = disk_letters;
                    next_emit = Instant::now() + Duration::from_secs(interval_sec as u64);
                    continue;
                }

                let now = Instant::now();
                let forced = force_emit.swap(false, Ordering::Relaxed);
                if now >= next_emit || disk_letters != last_disks || forced {
                    if let Some(st) = sampler.as_mut() {
                        let payload =
                            st.sample_with_flags(&disk_letters, eff_gpu, eff_vram, eff_disk_io);
                        bus.send(AppEvent::SysMetrics(payload));
                    }
                    last_disks = disk_letters;
                    next_emit = Instant::now() + Duration::from_secs(interval_sec as u64);
                } else {
                    // Sleep in short slices so toggling off or changing interval responds fast
                    let remaining = next_emit.saturating_duration_since(now);
                    let step = remaining.min(Duration::from_millis(250));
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

        let mut sampler = SamplerState::new(true, true, true);
        std::thread::sleep(Duration::from_millis(350));
        let m = sampler.sample(&drives);

        println!("drives={drives:?}");
        println!("sample={m:#?}");

        assert!((0.0..=100.0).contains(&m.cpu_pct));
        assert!(m.ram_total_gb > 0.5);
        assert!((0.0..=100.0).contains(&m.ram_pct));
        assert_eq!(m.disks.len(), drives.len());
        assert!(m.disk_total_gb.unwrap_or(0.0) > 0.5);
        for d in &m.disks {
            assert!(d.total_gb.unwrap_or(0.0) > 0.5, "expected positive total_gb for {}", d.letter);
        }
        assert!(m.uptime_sec > 0);
        if let Some(gpu) = m.gpu_pct {
            assert!((0.0..=100.0).contains(&gpu));
        }
        if let Some(vram) = m.vram_pct {
            assert!((0.0..=100.0).contains(&vram));
        }
        if let Some(pdh) = sampler.pdh.as_ref() {
            assert!(
                !pdh.gpu_uses_unfiltered_fallback,
                "filtered GPU Engine counters should open on Windows"
            );
            let scratch_bytes =
                pdh.array_scratch.capacity() * std::mem::size_of::<PDH_FMT_COUNTERVALUE_ITEM_W>();
            println!("filtered PDH scratch_bytes={scratch_bytes}");
            assert!(
                scratch_bytes < 512 * 1024,
                "filtered PDH scratch buffer should stay well below 512 KB, got {scratch_bytes}"
            );
        }
    }

    #[test]
    fn lazy_gpu_probe_skips_dxgi_when_gpu_and_vram_disabled() {
        let drives = list_local_drives();
        let mut sampler = SamplerState::new(false, false, false);
        assert!(!sampler.gpu_probed, "DXGI must not be probed when GPU & VRAM are off");
        assert!(sampler.primary_gpu.is_none());

        let m = sampler.sample_with_flags(&drives, false, false, false);
        assert!(!sampler.gpu_probed, "sampling CPU/RAM/Disk only must not trigger DXGI probe");
        assert!(m.gpu_pct.is_none());
        assert!(m.vram_pct.is_none());

        let _ = sampler.sample_with_flags(&drives, false, true, false);
        assert!(sampler.gpu_probed, "enabling VRAM must lazily trigger DXGI probe");
        if let Some(pdh) = sampler.pdh.as_ref() {
            assert!(pdh.has_vram, "enabling VRAM must open PDH Dedicated Usage counter");
            assert!(!pdh.has_gpu, "GPU Engine counter must stay closed when GPU is disabled");
        }

        let m_off = sampler.sample_with_flags(&drives, false, false, false);
        assert!(sampler.pdh.is_none(), "PDH session must close when GPU, VRAM, and Disk IO are off");
        assert!(m_off.vram_pct.is_none());
        assert!(m_off.vram_used_gb.is_none());
    }
}

