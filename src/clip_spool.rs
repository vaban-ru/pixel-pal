//! Tiered RAM + Disk clipboard history manager (Text + Images).
//!
//! Strict memory invariants:
//! - At most `MAX_TEXT_IN_RAM` (2) newest Text entries stay in RAM; older texts spill to `<spool_dir>/txt_<id>.utf8`.
//! - At most `MAX_IMAGE_IN_RAM` (1) newest Image entry stays in RAM as fast-compressed PNG bytes
//!   (`<= MAX_RAM_IMAGE_PNG_BYTES`, typically 0.4–1.5 MB instead of 16.6–33.2 MB raw BGRA);
//!   oversized or older images spill straight to `<spool_dir>/img_<id>.png` without re-encoding.
//! - Total history is capped at `MAX_ENTRIES` (40).
//! - Spool files live in a temporary local directory tagged with `boot.meta` (OS boot epoch seconds)
//!   and are automatically wiped on the first launch after an OS reboot.

use serde::{Deserialize, Serialize};
use std::collections::{HashSet, VecDeque};
use std::ops::Index;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

pub const MAX_ENTRIES: usize = 40;
pub const MAX_SPOOL_BYTES: u64 = 128 * 1024 * 1024; // 128 MB disk spool cap
pub const MAX_TEXT_IN_RAM: usize = 2;
pub const MAX_IMAGE_IN_RAM: usize = 1;
pub const MAX_RAM_IMAGE_PNG_BYTES: usize = 512 * 1024; // 512 KB cap for the 1 in-RAM PNG image; larger captures spill to disk with tiny thumb in RAM
pub const THUMB_MAX_W: u32 = 52;
pub const THUMB_MAX_H: u32 = 36;

const BOOT_DRIFT_TOLERANCE_SEC: i64 = 120;
const PREVIEW_MAX_CHARS: usize = 120;
const BOOT_META_FILE: &str = "boot.meta";
const INDEX_FILE: &str = "index.json";
const MAX_BOOT_META_BYTES: u64 = 128;
const MAX_INDEX_FILE_BYTES: u64 = 512 * 1024;
const MAX_TEXT_FILE_BYTES: u64 = 512 * 1024;
const MAX_THUMB_FILE_BYTES: u64 = 16 * 1024;
const MAX_IMAGE_FILE_BYTES: u64 = 24 * 1024 * 1024;
const MAX_IMAGE_DIM: u32 = 8192;
const MAX_IMAGE_PIXELS: u64 = 36_000_000;
const MAX_DECODE_BUF_BYTES: usize = 144 * 1024 * 1024;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TextStorage {
    InRam(String),
    OnDisk(PathBuf),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ImageStorage {
    /// Fast-compressed PNG bytes held in RAM (`<= MAX_RAM_IMAGE_PNG_BYTES`).
    InRamPng(Vec<u8>),
    /// Fast-compressed PNG file on disk (`img_<id>.png`).
    OnDisk(PathBuf),
}

#[derive(Clone, Debug)]
pub struct EncodedClipImage {
    pub width: u32,
    pub height: u32,
    pub hash: u64,
    pub png_bytes: Vec<u8>,
    pub thumb_pbgra: Vec<u8>,
    pub thumb_w: u32,
    pub thumb_h: u32,
}

/// Streaming area-box premultiplied BGRA thumbnail builder (`<= THUMB_MAX_W x THUMB_MAX_H`)
/// that consumes one row at a time with < 64 KB stack/heap footprint (zero full-frame allocation).
#[allow(dead_code)]
pub struct StreamingThumbBuilder {
    src_w: usize,
    src_h: usize,
    tw: usize,
    th: usize,
    /// Accumulated `(b, g, r, a, count)` per output thumbnail pixel.
    acc: Vec<[u64; 5]>,
}

impl StreamingThumbBuilder {
    pub fn new(src_w: u32, src_h: u32) -> Self {
        if src_w == 0 || src_h == 0 {
            return Self {
                src_w: 0,
                src_h: 0,
                tw: 0,
                th: 0,
                acc: Vec::new(),
            };
        }
        let scale = (THUMB_MAX_W as f64 / src_w as f64)
            .min(THUMB_MAX_H as f64 / src_h as f64)
            .min(1.0);
        let tw = ((src_w as f64 * scale).round() as usize).clamp(1, THUMB_MAX_W as usize);
        let th = ((src_h as f64 * scale).round() as usize).clamp(1, THUMB_MAX_H as usize);
        Self {
            src_w: src_w as usize,
            src_h: src_h as usize,
            tw,
            th,
            acc: vec![[0u64; 5]; tw * th],
        }
    }

    /// Feeds one top-down 32-bit BGRA row (opaque or alpha) into the thumbnail accumulators.
    pub fn push_row_bgra(&mut self, y: u32, row: &[u8], force_opaque: bool) {
        let y = y as usize;
        if self.tw == 0 || self.th == 0 || y >= self.src_h || row.len() < self.src_w * 4 {
            return;
        }
        let dy = (y * self.th) / self.src_h;
        let row_acc = &mut self.acc[dy * self.tw..(dy + 1) * self.tw];
        // Subsample wide rows so 4K-8K images stay ultra-fast while preserving exact box averages.
        let x_step = (self.src_w / (self.tw * 4)).max(1);
        let mut x = 0usize;
        while x < self.src_w {
            let dx = (x * self.tw) / self.src_w;
            let o = x * 4;
            let a = if force_opaque { 255u64 } else { row[o + 3] as u64 };
            let cell = &mut row_acc[dx];
            cell[0] += row[o] as u64;
            cell[1] += row[o + 1] as u64;
            cell[2] += row[o + 2] as u64;
            cell[3] += a;
            cell[4] += 1;
            x += x_step;
        }
    }

    /// Feeds one top-down row in PNG pixel layout (`Rgb`, `Rgba`, `Grayscale`, `GrayscaleAlpha`).
    pub fn push_row_png(&mut self, y: u32, row: &[u8], color_type: png::ColorType) {
        let y = y as usize;
        if self.tw == 0 || self.th == 0 || y >= self.src_h {
            return;
        }
        let dy = (y * self.th) / self.src_h;
        let row_acc = &mut self.acc[dy * self.tw..(dy + 1) * self.tw];
        let x_step = (self.src_w / (self.tw * 4)).max(1);
        let mut x = 0usize;
        match color_type {
            png::ColorType::Rgba if row.len() >= self.src_w * 4 => {
                while x < self.src_w {
                    let dx = (x * self.tw) / self.src_w;
                    let o = x * 4;
                    let cell = &mut row_acc[dx];
                    cell[0] += row[o + 2] as u64;
                    cell[1] += row[o + 1] as u64;
                    cell[2] += row[o] as u64;
                    cell[3] += row[o + 3] as u64;
                    cell[4] += 1;
                    x += x_step;
                }
            }
            png::ColorType::Rgb if row.len() >= self.src_w * 3 => {
                while x < self.src_w {
                    let dx = (x * self.tw) / self.src_w;
                    let o = x * 3;
                    let cell = &mut row_acc[dx];
                    cell[0] += row[o + 2] as u64;
                    cell[1] += row[o + 1] as u64;
                    cell[2] += row[o] as u64;
                    cell[3] += 255;
                    cell[4] += 1;
                    x += x_step;
                }
            }
            png::ColorType::GrayscaleAlpha if row.len() >= self.src_w * 2 => {
                while x < self.src_w {
                    let dx = (x * self.tw) / self.src_w;
                    let o = x * 2;
                    let g = row[o] as u64;
                    let cell = &mut row_acc[dx];
                    cell[0] += g;
                    cell[1] += g;
                    cell[2] += g;
                    cell[3] += row[o + 1] as u64;
                    cell[4] += 1;
                    x += x_step;
                }
            }
            png::ColorType::Grayscale if row.len() >= self.src_w => {
                while x < self.src_w {
                    let dx = (x * self.tw) / self.src_w;
                    let g = row[x] as u64;
                    let cell = &mut row_acc[dx];
                    cell[0] += g;
                    cell[1] += g;
                    cell[2] += g;
                    cell[3] += 255;
                    cell[4] += 1;
                    x += x_step;
                }
            }
            _ => {}
        }
    }

    pub fn finish(self) -> (Vec<u8>, u32, u32) {
        if self.tw == 0 || self.th == 0 {
            return (Vec::new(), 0, 0);
        }
        let mut out = vec![0u8; self.tw * self.th * 4];
        for (i, c) in self.acc.iter().enumerate() {
            let cnt = c[4].max(1);
            let b = (c[0] / cnt) as u32;
            let g = (c[1] / cnt) as u32;
            let r = (c[2] / cnt) as u32;
            let a = (c[3] / cnt) as u32;
            let off = i * 4;
            out[off] = ((b * a + 127) / 255) as u8;
            out[off + 1] = ((g * a + 127) / 255) as u8;
            out[off + 2] = ((r * a + 127) / 255) as u8;
            out[off + 3] = a as u8;
        }
        (out, self.tw as u32, self.th as u32)
    }
}

#[derive(Clone, Debug)]
pub enum ClipData {
    Text {
        char_count: usize,
        hash: u64,
        storage: TextStorage,
    },
    Image {
        width: u32,
        height: u32,
        hash: u64,
        /// Tiny premultiplied BGRA thumbnail (`<= 52x36`, `<= 7.5 KB`) for zero-I/O Hub rendering.
        thumb_pbgra: Vec<u8>,
        thumb_w: u32,
        thumb_h: u32,
        storage: ImageStorage,
    },
}

#[derive(Clone, Debug)]
pub struct ClipEntry {
    pub id: u64,
    pub time_str: String,
    /// Collapsed single-line preview (`<= 120` chars) for Text; empty for Image.
    pub preview: String,
    /// Total bytes occupied on disk by this entry (`0` while held in RAM).
    pub disk_bytes: u64,
    pub data: ClipData,
}

impl ClipEntry {
    pub fn is_on_disk(&self) -> bool {
        match &self.data {
            ClipData::Text { storage, .. } => matches!(storage, TextStorage::OnDisk(_)),
            ClipData::Image { storage, .. } => matches!(storage, ImageStorage::OnDisk(_)),
        }
    }

    pub fn is_image(&self) -> bool {
        matches!(self.data, ClipData::Image { .. })
    }

    pub fn image_dims(&self) -> Option<(u32, u32)> {
        match self.data {
            ClipData::Image { width, height, .. } => Some((width, height)),
            _ => None,
        }
    }
}

#[derive(Serialize, Deserialize)]
struct PersistedIndex {
    next_id: u64,
    entries: Vec<PersistedEntry>,
}

#[derive(Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
enum PersistedEntry {
    Text {
        id: u64,
        time_str: String,
        preview: String,
        char_count: usize,
        hash: u64,
        file: String,
    },
    Image {
        id: u64,
        time_str: String,
        width: u32,
        height: u32,
        hash: u64,
        file: String,
        thumb_file: Option<String>,
    },
}

pub struct ClipSpool {
    dir: PathBuf,
    boot_epoch_sec: i64,
    max_entries: usize,
    max_spool_bytes: u64,
    max_ram_image_png_bytes: usize,
    next_id: u64,
    entries: VecDeque<ClipEntry>,
    cleanup_dir_on_drop: bool,
}

impl Drop for ClipSpool {
    fn drop(&mut self) {
        if self.cleanup_dir_on_drop {
            if is_real_non_symlink_dir(&self.dir) {
                let _ = std::fs::remove_dir_all(&self.dir);
            }
        } else {
            // Flush in-RAM items to the spool dir so restarting Pixel Pal within the same
            // OS boot session restores the full clipboard history (still wiped on OS reboot).
            self.flush_for_same_boot_restart();
        }
    }
}

impl Index<usize> for ClipSpool {
    type Output = ClipEntry;

    fn index(&self, idx: usize) -> &Self::Output {
        &self.entries[idx]
    }
}

/// Returns the production temporary spool directory.
pub fn default_spool_dir() -> PathBuf {
    std::env::temp_dir()
        .join("com.vaban.pixel-pal")
        .join("clip_spool")
}

/// Returns the approximate Unix timestamp (seconds) of the current OS boot.
#[cfg(windows)]
pub fn current_boot_epoch_sec() -> i64 {
    let now_sec = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0);
    let up_ms = unsafe { windows::Win32::System::SystemInformation::GetTickCount64() };
    now_sec.saturating_sub((up_ms / 1000) as i64)
}

#[cfg(target_os = "macos")]
pub fn current_boot_epoch_sec() -> i64 {
    #[repr(C)]
    struct TimeVal {
        tv_sec: i64,
        tv_usec: i32,
        _pad: i32,
    }
    extern "C" {
        fn sysctlbyname(
            name: *const std::ffi::c_char,
            oldp: *mut std::ffi::c_void,
            oldlenp: *mut usize,
            newp: *mut std::ffi::c_void,
            newlen: usize,
        ) -> std::ffi::c_int;
    }
    let mut tv = TimeVal {
        tv_sec: 0,
        tv_usec: 0,
        _pad: 0,
    };
    let mut len = std::mem::size_of::<TimeVal>();
    let name = b"kern.boottime\0";
    let rc = unsafe {
        sysctlbyname(
            name.as_ptr() as *const std::ffi::c_char,
            &mut tv as *mut TimeVal as *mut std::ffi::c_void,
            &mut len,
            std::ptr::null_mut(),
            0,
        )
    };
    if rc == 0 && tv.tv_sec > 0 {
        return tv.tv_sec;
    }
    std::fs::metadata("/tmp")
        .and_then(|m| m.modified())
        .ok()
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

#[cfg(all(not(windows), not(target_os = "macos")))]
pub fn current_boot_epoch_sec() -> i64 {
    if let Ok(stat) = std::fs::read_to_string("/proc/stat") {
        for line in stat.lines() {
            if let Some(rest) = line.strip_prefix("btime ") {
                if let Ok(v) = rest.trim().parse::<i64>() {
                    return v;
                }
            }
        }
    }
    0
}

impl ClipSpool {
    /// Creates or reloads the production clipboard spool in `%TEMP%/com.vaban.pixel-pal/clip_spool`.
    pub fn new() -> Self {
        Self::with_dir(default_spool_dir(), current_boot_epoch_sec())
    }

    /// Creates an isolated temporary spool for unit tests; automatically deletes its directory on drop.
    pub fn new_for_tests() -> Self {
        static SEQ: AtomicU64 = AtomicU64::new(1);
        let n = SEQ.fetch_add(1, Ordering::Relaxed);
        let dir = std::env::temp_dir()
            .join("pixel-pal-test-clip-spool")
            .join(format!("p{}-s{n}", std::process::id()));
        let mut spool = Self::with_dir(dir, 1_700_000_000);
        spool.cleanup_dir_on_drop = true;
        spool
    }

    /// Creates or reloads a `ClipSpool` rooted at `dir` using `boot_epoch_sec` for reboot detection.
    pub fn with_dir(dir: PathBuf, boot_epoch_sec: i64) -> Self {
        Self::with_limits(dir, boot_epoch_sec, MAX_ENTRIES, MAX_SPOOL_BYTES)
    }

    /// Creates or reloads a `ClipSpool` with explicit item-count and total disk byte-size limits.
    pub fn with_limits(
        dir: PathBuf,
        boot_epoch_sec: i64,
        max_entries: usize,
        max_spool_bytes: u64,
    ) -> Self {
        let max_entries = max_entries.max(1);
        if has_symlink_parent(&dir)
            || std::fs::symlink_metadata(&dir).is_ok_and(|m| m.file_type().is_symlink())
        {
            return Self {
                dir,
                boot_epoch_sec,
                max_entries,
                max_spool_bytes,
                max_ram_image_png_bytes: MAX_RAM_IMAGE_PNG_BYTES,
                next_id: 1,
                entries: VecDeque::new(),
                cleanup_dir_on_drop: false,
            };
        }
        let meta_path = dir.join(BOOT_META_FILE);
        let saved_boot = regular_file_len(&meta_path)
            .filter(|&len| len <= MAX_BOOT_META_BYTES)
            .and_then(|_| std::fs::read_to_string(&meta_path).ok())
            .and_then(|s| s.trim().parse::<i64>().ok());

        let same_boot = saved_boot
            .is_some_and(|saved| (saved - boot_epoch_sec).abs() <= BOOT_DRIFT_TOLERANCE_SEC);

        if !same_boot {
            if is_real_non_symlink_dir(&dir) {
                let _ = std::fs::remove_dir_all(&dir);
            }
            if ensure_safe_spool_dir(&dir) {
                let _ = atomic_write_bytes(&meta_path, boot_epoch_sec.to_string().as_bytes());
            }
            return Self {
                dir,
                boot_epoch_sec,
                max_entries,
                max_spool_bytes,
                max_ram_image_png_bytes: MAX_RAM_IMAGE_PNG_BYTES,
                next_id: 1,
                entries: VecDeque::new(),
                cleanup_dir_on_drop: false,
            };
        }

        let dir_safe = ensure_safe_spool_dir(&dir);
        let mut spool = Self {
            dir,
            boot_epoch_sec,
            max_entries,
            max_spool_bytes,
            max_ram_image_png_bytes: MAX_RAM_IMAGE_PNG_BYTES,
            next_id: 1,
            entries: VecDeque::new(),
            cleanup_dir_on_drop: false,
        };
        if dir_safe {
            spool.load_same_boot_index();
        }
        spool
    }

    pub fn spool_dir(&self) -> &Path {
        &self.dir
    }

    pub fn total_disk_bytes(&self) -> u64 {
        self.entries.iter().map(|e| e.disk_bytes).sum()
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    pub fn iter(&self) -> std::collections::vec_deque::Iter<'_, ClipEntry> {
        self.entries.iter()
    }

    pub fn get(&self, idx: usize) -> Option<&ClipEntry> {
        self.entries.get(idx)
    }

    /// Pushes a text item to the front of clipboard history.
    /// Returns `true` if the history changed.
    pub fn push_text(&mut self, text: String, time_str: String) -> bool {
        if text.trim().is_empty() || crate::watcher::should_exclude_from_clipboard_history(&text) {
            return false;
        }
        let hash = hash_bytes(text.as_bytes());

        // Deduplicate by hash + exact content check
        if let Some(pos) = self.find_matching_text(hash, &text) {
            if let Some(removed) = self.entries.remove(pos) {
                self.remove_entry_files(&removed);
            }
        }

        let id = self.alloc_id();
        let preview = make_text_preview(&text);
        let char_count = text.chars().count();
        let mut text = text;
        text.shrink_to_fit();
        self.entries.push_front(ClipEntry {
            id,
            time_str,
            preview,
            disk_bytes: 0,
            data: ClipData::Text {
                char_count,
                hash,
                storage: TextStorage::InRam(text),
            },
        });
        self.enforce_tiering();
        true
    }

    /// Pushes a top-down 32-bit BGRA image to the front of clipboard history.
    /// Returns `true` if the history changed.
    pub fn push_image(
        &mut self,
        width: u32,
        height: u32,
        bgra: Vec<u8>,
        time_str: String,
    ) -> bool {
        let expected_len = (width as usize)
            .checked_mul(height as usize)
            .and_then(|px| px.checked_mul(4));
        if width == 0 || height == 0 || expected_len != Some(bgra.len()) {
            return false;
        }
        let hash = hash_image(width, height, &bgra);

        // Deduplicate by (width, height, hash)
        if let Some(pos) = self.entries.iter().position(|e| {
            matches!(
                e.data,
                ClipData::Image {
                    width: w,
                    height: h,
                    hash: eh,
                    ..
                } if w == width && h == height && eh == hash
            )
        }) {
            if let Some(removed) = self.entries.remove(pos) {
                self.remove_entry_files(&removed);
            }
        }

        let raw_len = bgra.len();
        let (thumb_pbgra, thumb_w, thumb_h) = make_thumb_pbgra(&bgra, width, height);
        // Immediately row-stream raw BGRA into compact fast PNG bytes (typically 0.4–1.5 MB
        // instead of 16.6–33.2 MB raw BGRA) and drop raw `bgra` right away!
        let Ok(mut png_bytes) = crate::screenshot::encode_bgra_to_png(&bgra, width, height) else {
            return false;
        };
        drop(bgra);
        png_bytes.shrink_to_fit();

        let id = self.alloc_id();
        self.entries.push_front(ClipEntry {
            id,
            time_str,
            preview: String::new(),
            disk_bytes: 0,
            data: ClipData::Image {
                width,
                height,
                hash,
                thumb_pbgra,
                thumb_w,
                thumb_h,
                storage: ImageStorage::InRamPng(png_bytes),
            },
        });
        let trimmed = self.enforce_tiering();
        if !trimmed && raw_len >= 4 * 1024 * 1024 {
            crate::win_monitor::trim_process_memory();
        }
        true
    }

    /// Pushes a pre-streamed PNG clipboard image (`EncodedClipImage`) directly into history
    /// without ever allocating a full-frame raw BGRA buffer in RAM.
    pub fn push_encoded_image(&mut self, mut img: EncodedClipImage, time_str: String) -> bool {
        if img.width == 0 || img.height == 0 || img.png_bytes.is_empty() {
            return false;
        }
        // Deduplicate by (width, height, hash)
        if let Some(pos) = self.entries.iter().position(|e| {
            matches!(
                e.data,
                ClipData::Image {
                    width: w,
                    height: h,
                    hash: eh,
                    ..
                } if w == img.width && h == img.height && eh == img.hash
            )
        }) {
            if let Some(removed) = self.entries.remove(pos) {
                self.remove_entry_files(&removed);
            }
        }

        img.png_bytes.shrink_to_fit();
        let id = self.alloc_id();
        self.entries.push_front(ClipEntry {
            id,
            time_str,
            preview: String::new(),
            disk_bytes: 0,
            data: ClipData::Image {
                width: img.width,
                height: img.height,
                hash: img.hash,
                thumb_pbgra: img.thumb_pbgra,
                thumb_w: img.thumb_w,
                thumb_h: img.thumb_h,
                storage: ImageStorage::InRamPng(img.png_bytes),
            },
        });
        let _ = self.enforce_tiering();
        true
    }

    /// Loads the full text of entry `idx` from RAM or disk on demand.
    pub fn get_text(&self, idx: usize) -> Result<String, String> {
        let entry = self
            .entries
            .get(idx)
            .ok_or_else(|| "clipboard entry index out of bounds".to_string())?;
        match &entry.data {
            ClipData::Text { storage, .. } => match storage {
                TextStorage::InRam(s) => Ok(s.clone()),
                TextStorage::OnDisk(path) => {
                    let Some(len) = regular_file_len(path) else {
                        return Err("text spool file missing or unsafe".to_string());
                    };
                    if len > MAX_TEXT_FILE_BYTES {
                        return Err("text spool file exceeds size limit".to_string());
                    }
                    std::fs::read_to_string(path).map_err(|e| format!("read text spool failed: {e}"))
                }
            },
            ClipData::Image { .. } => Err("clipboard entry is an image, not text".to_string()),
        }
    }

    /// Loads the full top-down BGRA32 image `(bgra, width, height)` of entry `idx` from RAM or disk on demand.
    pub fn get_image_bgra(&self, idx: usize) -> Result<(Vec<u8>, u32, u32), String> {
        let entry = self
            .entries
            .get(idx)
            .ok_or_else(|| "clipboard entry index out of bounds".to_string())?;
        match &entry.data {
            ClipData::Image { storage, .. } => match storage {
                ImageStorage::InRamPng(png_bytes) => {
                    decode_png_reader(std::io::Cursor::new(png_bytes.as_slice()))
                }
                ImageStorage::OnDisk(path) => decode_png_to_bgra(path),
            },
            ClipData::Text { .. } => Err("clipboard entry is text, not an image".to_string()),
        }
    }

    /// Clears all clipboard history entries from RAM and deletes all spooled files (preserving `boot.meta`).
    pub fn clear(&mut self) {
        self.entries.clear();
        self.wipe_spool_files_keep_boot_meta();
        crate::win_monitor::trim_process_memory();
    }

    fn alloc_id(&mut self) -> u64 {
        let id = self.next_id;
        self.next_id = self.next_id.saturating_add(1);
        id
    }

    fn text_path(&self, id: u64) -> PathBuf {
        self.dir.join(format!("txt_{id}.utf8"))
    }

    fn image_path(&self, id: u64) -> PathBuf {
        self.dir.join(format!("img_{id}.png"))
    }

    fn thumb_path(&self, id: u64) -> PathBuf {
        self.dir.join(format!("thumb_{id}.bin"))
    }

    fn find_matching_text(&self, target_hash: u64, target_text: &str) -> Option<usize> {
        for (i, entry) in self.entries.iter().enumerate() {
            if let ClipData::Text {
                hash, ref storage, ..
            } = entry.data
            {
                if hash != target_hash {
                    continue;
                }
                match storage {
                    TextStorage::InRam(s) if s == target_text => return Some(i),
                    TextStorage::OnDisk(path)
                        if regular_file_len(path).is_some_and(|len| len <= MAX_TEXT_FILE_BYTES) => {
                            if let Ok(existing) = std::fs::read_to_string(path) {
                                if existing == target_text {
                                    return Some(i);
                                }
                            }
                        }
                    _ => {}
                }
            }
        }
        None
    }

    fn remove_entry_files(&self, entry: &ClipEntry) {
        match &entry.data {
            ClipData::Text {
                storage: TextStorage::OnDisk(path),
                ..
            } => {
                remove_regular_file_if_safe(path);
            }
            ClipData::Image {
                storage: ImageStorage::OnDisk(path),
                ..
            } => {
                remove_regular_file_if_safe(path);
                remove_regular_file_if_safe(&self.thumb_path(entry.id));
            }
            _ => {}
        }
    }

    fn wipe_spool_files_keep_boot_meta(&self) {
        if !is_real_non_symlink_dir(&self.dir) {
            return;
        }
        if let Ok(rd) = std::fs::read_dir(&self.dir) {
            for ent in rd.flatten() {
                let name = ent.file_name();
                if name.to_string_lossy() == BOOT_META_FILE {
                    continue;
                }
                let Ok(ft) = ent.file_type() else {
                    continue;
                };
                if ft.is_symlink() {
                    continue;
                }
                let path = ent.path();
                if ft.is_dir() {
                    let _ = std::fs::remove_dir_all(path);
                } else if ft.is_file() {
                    let _ = std::fs::remove_file(path);
                }
            }
        }
    }

    /// Enforces strict RAM limits (`<= 2` Texts, `<= 1` Image `<= max_ram_image_png_bytes`),
    /// item-count cap (`max_entries`), and total disk spool byte-size cap (`max_spool_bytes`),
    /// automatically evicting oldest entries and deleting their disk files whenever either limit is exceeded.
    /// Returns `true` if `trim_process_memory()` was called.
    fn enforce_tiering(&mut self) -> bool {
        let dir_safe = ensure_safe_spool_dir(&self.dir);
        while self.entries.len() > self.max_entries {
            if let Some(popped) = self.entries.pop_back() {
                self.remove_entry_files(&popped);
            }
        }
        if !dir_safe {
            return false;
        }

        let mut text_seen = 0usize;
        let mut image_seen = 0usize;
        let mut spilled_image = false;
        let max_ram_png = self.max_ram_image_png_bytes;

        for entry in &mut self.entries {
            let id = entry.id;
            match &mut entry.data {
                ClipData::Text { storage, .. } => {
                    if text_seen >= MAX_TEXT_IN_RAM {
                        if let TextStorage::InRam(s) = storage {
                            let path = self.dir.join(format!("txt_{id}.utf8"));
                            let byte_len = s.len() as u64;
                            if atomic_write_bytes(&path, s.as_bytes()).is_ok() {
                                *storage = TextStorage::OnDisk(path);
                                entry.disk_bytes = byte_len;
                            }
                        }
                    } else if matches!(storage, TextStorage::InRam(_)) {
                        entry.disk_bytes = 0;
                    }
                    text_seen += 1;
                }
                ClipData::Image {
                    thumb_pbgra,
                    thumb_w,
                    thumb_h,
                    storage,
                    ..
                } => {
                    let oversized_in_ram = matches!(
                        storage,
                        ImageStorage::InRamPng(bytes) if bytes.len() > max_ram_png
                    );
                    if image_seen >= MAX_IMAGE_IN_RAM || oversized_in_ram {
                        if let ImageStorage::InRamPng(png_bytes) = storage {
                            let path = self.dir.join(format!("img_{id}.png"));
                            // Write already-compressed PNG bytes straight to disk (zero re-encoding!).
                            if atomic_write_bytes(&path, png_bytes).is_ok() {
                                let tpath = self.dir.join(format!("thumb_{id}.bin"));
                                let _ = write_thumb_bin(&tpath, *thumb_w, *thumb_h, thumb_pbgra);
                                let img_sz = regular_file_len(&path).unwrap_or(0);
                                let thumb_sz = regular_file_len(&tpath).unwrap_or(0);
                                *storage = ImageStorage::OnDisk(path);
                                entry.disk_bytes = img_sz.saturating_add(thumb_sz);
                                spilled_image = true;
                            }
                        }
                    } else if matches!(storage, ImageStorage::InRamPng(_)) {
                        entry.disk_bytes = 0;
                    }
                    image_seen += 1;
                }
            }
        }

        // Auto-evict oldest entries from the tail whenever total disk spool exceeds max_spool_bytes
        // (always keeping at least the newest item at index 0).
        while self.entries.len() > 1 && self.total_disk_bytes() > self.max_spool_bytes {
            if let Some(popped) = self.entries.pop_back() {
                self.remove_entry_files(&popped);
            }
        }

        self.save_index_disk_entries();

        if spilled_image {
            crate::win_monitor::trim_process_memory();
        }
        spilled_image
    }

    fn prune_orphan_files(&self) {
        if !is_real_non_symlink_dir(&self.dir) {
            return;
        }
        let mut keep_files: HashSet<String> = HashSet::new();
        keep_files.insert(BOOT_META_FILE.to_string());
        keep_files.insert(INDEX_FILE.to_string());
        for entry in &self.entries {
            match &entry.data {
                ClipData::Text {
                    storage: TextStorage::OnDisk(path),
                    ..
                } => {
                    if let Some(name) = path.file_name().and_then(|s| s.to_str()) {
                        keep_files.insert(name.to_string());
                    }
                }
                ClipData::Image {
                    storage: ImageStorage::OnDisk(path),
                    ..
                } => {
                    if let Some(name) = path.file_name().and_then(|s| s.to_str()) {
                        keep_files.insert(name.to_string());
                    }
                    keep_files.insert(format!("thumb_{}.bin", entry.id));
                }
                _ => {}
            }
        }
        if let Ok(rd) = std::fs::read_dir(&self.dir) {
            for ent in rd.flatten() {
                let name = ent.file_name().to_string_lossy().into_owned();
                if !keep_files.contains(&name) {
                    let Ok(ft) = ent.file_type() else {
                        continue;
                    };
                    if ft.is_symlink() {
                        continue;
                    }
                    let p = ent.path();
                    if ft.is_dir() {
                        let _ = std::fs::remove_dir_all(p);
                    } else if ft.is_file() {
                        let _ = std::fs::remove_file(p);
                    }
                }
            }
        }
    }

    /// Writes `index.json` for all entries currently backed on disk.
    fn save_index_disk_entries(&self) {
        if !is_real_non_symlink_dir(&self.dir) {
            return;
        }
        let mut persisted = Vec::new();
        for entry in &self.entries {
            match &entry.data {
                ClipData::Text {
                    char_count,
                    hash,
                    storage: TextStorage::OnDisk(path),
                } => {
                    if let Some(fname) = path.file_name().and_then(|s| s.to_str()) {
                        persisted.push(PersistedEntry::Text {
                            id: entry.id,
                            time_str: entry.time_str.clone(),
                            preview: entry.preview.clone(),
                            char_count: *char_count,
                            hash: *hash,
                            file: fname.to_string(),
                        });
                    }
                }
                ClipData::Image {
                    width,
                    height,
                    hash,
                    storage: ImageStorage::OnDisk(path),
                    ..
                } => {
                    if let Some(fname) = path.file_name().and_then(|s| s.to_str()) {
                        let tname = format!("thumb_{}.bin", entry.id);
                        let thumb_file = if is_regular_non_symlink_file(&self.dir.join(&tname)) {
                            Some(tname)
                        } else {
                            None
                        };
                        persisted.push(PersistedEntry::Image {
                            id: entry.id,
                            time_str: entry.time_str.clone(),
                            width: *width,
                            height: *height,
                            hash: *hash,
                            file: fname.to_string(),
                            thumb_file,
                        });
                    }
                }
                _ => {}
            }
        }
        let idx = PersistedIndex {
            next_id: self.next_id,
            entries: persisted,
        };
        if let Ok(bytes) = serde_json::to_vec(&idx) {
            let _ = atomic_write_bytes(&self.dir.join(INDEX_FILE), &bytes);
        }
    }

    /// Called on graceful drop so in-RAM entries survive an app restart within the same OS boot.
    fn flush_for_same_boot_restart(&mut self) {
        if self.entries.is_empty() {
            return;
        }
        if !ensure_safe_spool_dir(&self.dir) {
            return;
        }
        let mut persisted = Vec::with_capacity(self.entries.len());
        for entry in &self.entries {
            match &entry.data {
                ClipData::Text {
                    char_count,
                    hash,
                    storage,
                } => {
                    let fname = format!("txt_{}.utf8", entry.id);
                    let path = self.dir.join(&fname);
                    let ok = match storage {
                        TextStorage::InRam(s) => atomic_write_bytes(&path, s.as_bytes()).is_ok(),
                        TextStorage::OnDisk(p) => is_regular_non_symlink_file(p),
                    };
                    if ok {
                        persisted.push(PersistedEntry::Text {
                            id: entry.id,
                            time_str: entry.time_str.clone(),
                            preview: entry.preview.clone(),
                            char_count: *char_count,
                            hash: *hash,
                            file: fname,
                        });
                    }
                }
                ClipData::Image {
                    width,
                    height,
                    hash,
                    thumb_pbgra,
                    thumb_w,
                    thumb_h,
                    storage,
                } => {
                    let fname = format!("img_{}.png", entry.id);
                    let path = self.dir.join(&fname);
                    let tname = format!("thumb_{}.bin", entry.id);
                    let tpath = self.dir.join(&tname);
                    let ok = match storage {
                        ImageStorage::InRamPng(png_bytes) => {
                            let img_ok = atomic_write_bytes(&path, png_bytes).is_ok();
                            if img_ok {
                                let _ = write_thumb_bin(&tpath, *thumb_w, *thumb_h, thumb_pbgra);
                            }
                            img_ok
                        }
                        ImageStorage::OnDisk(p) => is_regular_non_symlink_file(p),
                    };
                    if ok {
                        let thumb_file = if is_regular_non_symlink_file(&tpath) {
                            Some(tname)
                        } else {
                            None
                        };
                        persisted.push(PersistedEntry::Image {
                            id: entry.id,
                            time_str: entry.time_str.clone(),
                            width: *width,
                            height: *height,
                            hash: *hash,
                            file: fname,
                            thumb_file,
                        });
                    }
                }
            }
        }
        let idx = PersistedIndex {
            next_id: self.next_id,
            entries: persisted,
        };
        if let Ok(bytes) = serde_json::to_vec(&idx) {
            let _ = atomic_write_bytes(&self.dir.join(INDEX_FILE), &bytes);
        }
        let _ = atomic_write_bytes(
            &self.dir.join(BOOT_META_FILE),
            self.boot_epoch_sec.to_string().as_bytes(),
        );
    }

    fn load_same_boot_index(&mut self) {
        if !is_real_non_symlink_dir(&self.dir) {
            return;
        }
        let idx_path = self.dir.join(INDEX_FILE);
        let Some(idx_len) = regular_file_len(&idx_path) else {
            self.wipe_spool_files_keep_boot_meta();
            return;
        };
        if idx_len > MAX_INDEX_FILE_BYTES {
            self.wipe_spool_files_keep_boot_meta();
            return;
        }
        let Ok(raw) = std::fs::read(&idx_path) else {
            self.wipe_spool_files_keep_boot_meta();
            return;
        };
        let Ok(parsed) = serde_json::from_slice::<PersistedIndex>(&raw) else {
            self.wipe_spool_files_keep_boot_meta();
            return;
        };

        self.next_id = parsed.next_id.max(1);
        let mut seen_ids: HashSet<u64> = HashSet::new();
        let mut seen_files: HashSet<String> = HashSet::new();
        let mut text_seen = 0usize;
        let mut image_seen = 0usize;
        for item in parsed.entries {
            if self.entries.len() >= self.max_entries {
                break;
            }
            match item {
                PersistedEntry::Text {
                    id,
                    time_str,
                    preview,
                    char_count,
                    hash,
                    file,
                } => {
                    if !seen_ids.insert(id) {
                        continue;
                    }
                    if !is_safe_filename(&file) || file != format!("txt_{id}.utf8") {
                        continue;
                    }
                    if !seen_files.insert(file.to_ascii_lowercase()) {
                        continue;
                    }
                    let path = self.dir.join(&file);
                    let Some(sz) = regular_file_len(&path) else {
                        continue;
                    };
                    if sz > MAX_TEXT_FILE_BYTES {
                        continue;
                    }
                    let Ok(text) = std::fs::read_to_string(&path) else {
                        continue;
                    };
                    if text.trim().is_empty()
                        || crate::watcher::should_exclude_from_clipboard_history(&text)
                    {
                        remove_regular_file_if_safe(&path);
                        continue;
                    }
                    self.next_id = self.next_id.max(id.saturating_add(1));
                    let (storage, disk_bytes) = if text_seen < MAX_TEXT_IN_RAM {
                        remove_regular_file_if_safe(&path);
                        (TextStorage::InRam(text), 0)
                    } else {
                        drop(text);
                        (TextStorage::OnDisk(path), sz)
                    };
                    text_seen += 1;
                    self.entries.push_back(ClipEntry {
                        id,
                        time_str,
                        preview,
                        disk_bytes,
                        data: ClipData::Text {
                            char_count,
                            hash,
                            storage,
                        },
                    });
                }
                PersistedEntry::Image {
                    id,
                    time_str,
                    width,
                    height,
                    hash,
                    file,
                    thumb_file,
                } => {
                    if !seen_ids.insert(id) {
                        continue;
                    }
                    if width == 0
                        || height == 0
                        || width > MAX_IMAGE_DIM
                        || height > MAX_IMAGE_DIM
                        || (width as u64).saturating_mul(height as u64) > MAX_IMAGE_PIXELS
                    {
                        continue;
                    }
                    if !is_safe_filename(&file) || file != format!("img_{id}.png") {
                        continue;
                    }
                    if !seen_files.insert(file.to_ascii_lowercase()) {
                        continue;
                    }
                    let expected_thumb = format!("thumb_{id}.bin");
                    if let Some(ref tf) = thumb_file {
                        if !is_safe_filename(tf) || *tf != expected_thumb {
                            continue;
                        }
                    }
                    let path = self.dir.join(&file);
                    let Some(file_len) = regular_file_len(&path) else {
                        continue;
                    };
                    if file_len > MAX_IMAGE_FILE_BYTES {
                        continue;
                    }
                    self.next_id = self.next_id.max(id.saturating_add(1));
                    let safe_tfile = thumb_file.filter(|f| seen_files.insert(f.to_ascii_lowercase()));
                    if image_seen < MAX_IMAGE_IN_RAM
                        && file_len <= self.max_ram_image_png_bytes as u64
                    {
                        if let Ok(png_bytes) = std::fs::read(&path) {
                            let thumb_loaded = safe_tfile
                                .as_ref()
                                .and_then(|tf| read_thumb_bin(&self.dir.join(tf)));
                            let (thumb_pbgra, thumb_w, thumb_h) = match thumb_loaded {
                                Some(t) => t,
                                None => match decode_png_reader(std::io::Cursor::new(
                                    png_bytes.as_slice(),
                                )) {
                                    Ok((bgra, dw, dh)) => make_thumb_pbgra(&bgra, dw, dh),
                                    Err(_) => continue,
                                },
                            };
                            remove_regular_file_if_safe(&path);
                            if let Some(ref tf) = safe_tfile {
                                remove_regular_file_if_safe(&self.dir.join(tf));
                            }
                            image_seen += 1;
                            self.entries.push_back(ClipEntry {
                                id,
                                time_str,
                                preview: String::new(),
                                disk_bytes: 0,
                                data: ClipData::Image {
                                    width,
                                    height,
                                    hash,
                                    thumb_pbgra,
                                    thumb_w,
                                    thumb_h,
                                    storage: ImageStorage::InRamPng(png_bytes),
                                },
                            });
                        }
                    } else {
                        let thumb_loaded = safe_tfile
                            .as_ref()
                            .and_then(|tf| read_thumb_bin(&self.dir.join(tf)));
                        let tpath = self.thumb_path(id);
                        let (thumb_pbgra, thumb_w, thumb_h) = match thumb_loaded {
                            Some(t) => t,
                            None => match decode_png_to_bgra(&path) {
                                Ok((bgra, dw, dh)) => {
                                    let t = make_thumb_pbgra(&bgra, dw, dh);
                                    let _ = write_thumb_bin(&tpath, t.1, t.2, &t.0);
                                    t
                                }
                                Err(_) => continue,
                            },
                        };
                        let img_sz = regular_file_len(&path).unwrap_or(0);
                        let thumb_sz = regular_file_len(&tpath).unwrap_or(0);
                        image_seen += 1;
                        self.entries.push_back(ClipEntry {
                            id,
                            time_str,
                            preview: String::new(),
                            disk_bytes: img_sz.saturating_add(thumb_sz),
                            data: ClipData::Image {
                                width,
                                height,
                                hash,
                                thumb_pbgra,
                                thumb_w,
                                thumb_h,
                                storage: ImageStorage::OnDisk(path),
                            },
                        });
                    }
                }
            }
        }

        // Enforce limits on reloaded entries and prune any unreferenced orphan files.
        while self.entries.len() > self.max_entries {
            if let Some(popped) = self.entries.pop_back() {
                self.remove_entry_files(&popped);
            }
        }
        while self.entries.len() > 1 && self.total_disk_bytes() > self.max_spool_bytes {
            if let Some(popped) = self.entries.pop_back() {
                self.remove_entry_files(&popped);
            }
        }
        self.prune_orphan_files();
        self.save_index_disk_entries();
    }
}

fn is_safe_filename(name: &str) -> bool {
    if name.is_empty()
        || !name.is_ascii()
        || name.starts_with('.')
        || name.contains('/')
        || name.contains('\\')
        || name.contains(':')
        || name.contains("..")
        || name.eq_ignore_ascii_case(BOOT_META_FILE)
        || name.eq_ignore_ascii_case(INDEX_FILE)
    {
        return false;
    }
    let digits = if let Some(rest) = name.strip_prefix("txt_") {
        rest.strip_suffix(".utf8")
    } else if let Some(rest) = name.strip_prefix("img_") {
        rest.strip_suffix(".png")
    } else if let Some(rest) = name.strip_prefix("thumb_") {
        rest.strip_suffix(".bin")
    } else {
        None
    };
    matches!(
        digits,
        Some(d) if (1..=20).contains(&d.len()) && d.bytes().all(|b| b.is_ascii_digit())
    )
}

fn is_regular_non_symlink_file(path: &Path) -> bool {
    std::fs::symlink_metadata(path)
        .is_ok_and(|m| m.file_type().is_file() && !m.file_type().is_symlink())
}

fn regular_file_len(path: &Path) -> Option<u64> {
    let meta = std::fs::symlink_metadata(path).ok()?;
    if meta.file_type().is_file() && !meta.file_type().is_symlink() {
        Some(meta.len())
    } else {
        None
    }
}

fn has_symlink_parent(dir: &Path) -> bool {
    dir.parent().is_some_and(|parent| {
        std::fs::symlink_metadata(parent).is_ok_and(|m| m.file_type().is_symlink())
    })
}

fn is_real_non_symlink_dir(dir: &Path) -> bool {
    std::fs::symlink_metadata(dir)
        .is_ok_and(|m| m.file_type().is_dir() && !m.file_type().is_symlink())
}

fn ensure_safe_spool_dir(dir: &Path) -> bool {
    if has_symlink_parent(dir) {
        return false;
    }
    match std::fs::symlink_metadata(dir) {
        Ok(meta) => meta.file_type().is_dir() && !meta.file_type().is_symlink(),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            std::fs::create_dir_all(dir).is_ok() && is_real_non_symlink_dir(dir)
        }
        Err(_) => false,
    }
}

fn remove_regular_file_if_safe(path: &Path) {
    if is_regular_non_symlink_file(path) {
        let _ = std::fs::remove_file(path);
    }
}

fn atomic_write_bytes(path: &Path, bytes: &[u8]) -> Result<(), String> {
    let parent = path
        .parent()
        .ok_or_else(|| "atomic write path has no parent".to_string())?;
    if !is_real_non_symlink_dir(parent) {
        return Err("spool directory is missing or symlink".to_string());
    }
    if std::fs::symlink_metadata(path).is_ok_and(|m| m.file_type().is_symlink()) {
        return Err("refusing to overwrite symlink".to_string());
    }
    crate::storage::write_bytes_atomic(path, bytes)
}

/// Decodes a PNG file back into top-down 32-bit BGRA pixels.
fn decode_png_to_bgra(path: &Path) -> Result<(Vec<u8>, u32, u32), String> {
    let Some(len) = regular_file_len(path) else {
        return Err("image spool file missing or unsafe".to_string());
    };
    if len > MAX_IMAGE_FILE_BYTES {
        return Err(format!("image spool file exceeds size limit: {len}"));
    }
    let file = std::fs::File::open(path).map_err(|e| format!("open image spool failed: {e}"))?;
    decode_png_reader(std::io::BufReader::new(file))
}

fn decode_png_reader<R: std::io::Read>(reader_src: R) -> Result<(Vec<u8>, u32, u32), String> {
    let mut decoder = png::Decoder::new(reader_src);
    decoder.set_transformations(png::Transformations::EXPAND | png::Transformations::STRIP_16);
    let mut reader = decoder
        .read_info()
        .map_err(|e| format!("png read_info failed: {e}"))?;
    let hdr = reader.info();
    let hdr_w = hdr.width;
    let hdr_h = hdr.height;
    if hdr_w == 0
        || hdr_h == 0
        || hdr_w > MAX_IMAGE_DIM
        || hdr_h > MAX_IMAGE_DIM
        || (hdr_w as u64).saturating_mul(hdr_h as u64) > MAX_IMAGE_PIXELS
    {
        return Err(format!("png dimensions exceed limits: {hdr_w}x{hdr_h}"));
    }
    let out_size = reader.output_buffer_size();
    if out_size == 0 || out_size > MAX_DECODE_BUF_BYTES {
        return Err(format!("png output buffer exceeds limit: {out_size}"));
    }
    let mut buf = vec![0u8; out_size];
    let info = reader
        .next_frame(&mut buf)
        .map_err(|e| format!("png decode frame failed: {e}"))?;
    let w = info.width;
    let h = info.height;
    let px_count = (w as usize)
        .checked_mul(h as usize)
        .ok_or("png dimension overflow")?;
    let raw = &buf[..info.buffer_size()];
    match info.color_type {
        png::ColorType::Rgba => {
            buf.truncate(px_count * 4);
            for px in buf.as_chunks_mut::<4>().0 {
                px.swap(0, 2);
            }
            Ok((buf, w, h))
        }
        png::ColorType::Rgb => {
            let mut bgra = Vec::with_capacity(px_count * 4);
            for px in raw.as_chunks::<3>().0 {
                bgra.extend_from_slice(&[px[2], px[1], px[0], 255]);
            }
            Ok((bgra, w, h))
        }
        png::ColorType::GrayscaleAlpha => {
            let mut bgra = Vec::with_capacity(px_count * 4);
            for px in raw.as_chunks::<2>().0 {
                bgra.extend_from_slice(&[px[0], px[0], px[0], px[1]]);
            }
            Ok((bgra, w, h))
        }
        png::ColorType::Grayscale => {
            let mut bgra = Vec::with_capacity(px_count * 4);
            for &g in raw.iter().take(px_count) {
                bgra.extend_from_slice(&[g, g, g, 255]);
            }
            Ok((bgra, w, h))
        }
        other => Err(format!("unsupported png color type: {other:?}")),
    }
}

fn write_thumb_bin(path: &Path, w: u32, h: u32, pbgra: &[u8]) -> Result<(), String> {
    let mut data = Vec::with_capacity(8 + pbgra.len());
    data.extend_from_slice(&w.to_le_bytes());
    data.extend_from_slice(&h.to_le_bytes());
    data.extend_from_slice(pbgra);
    atomic_write_bytes(path, &data)
}

fn read_thumb_bin(path: &Path) -> Option<(Vec<u8>, u32, u32)> {
    let len = regular_file_len(path)?;
    if !(8..=MAX_THUMB_FILE_BYTES).contains(&len) {
        return None;
    }
    let data = std::fs::read(path).ok()?;
    if data.len() < 8 {
        return None;
    }
    let w = u32::from_le_bytes(data[0..4].try_into().ok()?);
    let h = u32::from_le_bytes(data[4..8].try_into().ok()?);
    if w == 0 || h == 0 || w > THUMB_MAX_W || h > THUMB_MAX_H {
        return None;
    }
    let expected = (w as usize) * (h as usize) * 4;
    if data.len() != 8 + expected {
        return None;
    }
    Some((data[8..].to_vec(), w, h))
}

/// Generates a compact premultiplied BGRA thumbnail fitting inside `THUMB_MAX_W x THUMB_MAX_H`
/// using area-box averaging for crisp downscaled screenshots.
pub fn make_thumb_pbgra(bgra: &[u8], src_w: u32, src_h: u32) -> (Vec<u8>, u32, u32) {
    if src_w == 0 || src_h == 0 || bgra.len() < (src_w as usize) * (src_h as usize) * 4 {
        return (Vec::new(), 0, 0);
    }
    let scale = (THUMB_MAX_W as f64 / src_w as f64)
        .min(THUMB_MAX_H as f64 / src_h as f64)
        .min(1.0);
    let tw = ((src_w as f64 * scale).round() as u32).clamp(1, THUMB_MAX_W);
    let th = ((src_h as f64 * scale).round() as u32).clamp(1, THUMB_MAX_H);
    let mut out = vec![0u8; (tw as usize) * (th as usize) * 4];

    let sw = src_w as usize;
    let sh = src_h as usize;
    for dy in 0..th as usize {
        let y0 = (dy * sh) / (th as usize);
        let y1 = (((dy + 1) * sh) / (th as usize)).max(y0 + 1).min(sh);
        // Subsample large spans so 4K thumbnails compute in <0.5ms
        let y_step = ((y1 - y0) / 8).max(1);
        for dx in 0..tw as usize {
            let x0 = (dx * sw) / (tw as usize);
            let x1 = (((dx + 1) * sw) / (tw as usize)).max(x0 + 1).min(sw);
            let x_step = ((x1 - x0) / 8).max(1);

            let mut sb = 0u64;
            let mut sg = 0u64;
            let mut sr = 0u64;
            let mut sa = 0u64;
            let mut count = 0u64;

            let mut sy = y0;
            while sy < y1 {
                let row_off = sy * sw * 4;
                let mut sx = x0;
                while sx < x1 {
                    let off = row_off + sx * 4;
                    sb += bgra[off] as u64;
                    sg += bgra[off + 1] as u64;
                    sr += bgra[off + 2] as u64;
                    sa += bgra[off + 3] as u64;
                    count += 1;
                    sx += x_step;
                }
                sy += y_step;
            }

            if count == 0 {
                continue;
            }
            let b = (sb / count) as u32;
            let g = (sg / count) as u32;
            let r = (sr / count) as u32;
            let a = (sa / count) as u32;
            let dst = (dy * (tw as usize) + dx) * 4;
            out[dst] = ((b * a + 127) / 255) as u8;
            out[dst + 1] = ((g * a + 127) / 255) as u8;
            out[dst + 2] = ((r * a + 127) / 255) as u8;
            out[dst + 3] = a as u8;
        }
    }

    (out, tw, th)
}

fn make_text_preview(text: &str) -> String {
    let mut collapsed = String::with_capacity(text.len().min(PREVIEW_MAX_CHARS + 8));
    let mut prev_ws = true;
    let mut char_len = 0usize;
    let mut truncated = false;
    for ch in text.chars() {
        if ch.is_whitespace() {
            if !prev_ws {
                if char_len >= PREVIEW_MAX_CHARS {
                    truncated = true;
                    break;
                }
                collapsed.push(' ');
                char_len += 1;
                prev_ws = true;
            }
        } else {
            if char_len >= PREVIEW_MAX_CHARS {
                truncated = true;
                break;
            }
            collapsed.push(ch);
            char_len += 1;
            prev_ws = false;
        }
    }
    let trimmed = collapsed.trim_end();
    if truncated {
        format!("{trimmed}…")
    } else {
        trimmed.to_string()
    }
}

/// Deterministic 64-bit block hash (fast even on multi-megabyte images, stable across restarts).
fn hash_bytes(bytes: &[u8]) -> u64 {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325 ^ (bytes.len() as u64);
    let (chunks, remainder) = bytes.as_chunks::<8>();
    for chunk in chunks {
        let word = u64::from_le_bytes(*chunk);
        h ^= word;
        h = h.wrapping_mul(0x0000_0100_0000_01b3);
        h ^= h >> 33;
    }
    for &b in remainder {
        h ^= b as u64;
        h = h.wrapping_mul(0x0000_0100_0000_01b3);
    }
    h ^ (h >> 33)
}

fn hash_image(width: u32, height: u32, bgra: &[u8]) -> u64 {
    let dim_seed = ((width as u64) << 32) | (height as u64);
    let body = hash_bytes(bgra);
    (body ^ dim_seed).wrapping_mul(0x9e37_79b9_7f4a_7c15)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn unique_test_dir(tag: &str) -> PathBuf {
        static COUNTER: AtomicU64 = AtomicU64::new(1);
        let c = COUNTER.fetch_add(1, Ordering::Relaxed);
        let dir = std::env::temp_dir()
            .join("pixel-pal-clip-spool-tests")
            .join(format!("{tag}-p{}-{c}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        dir
    }

    fn synthetic_bgra(w: u32, h: u32, seed: u8) -> Vec<u8> {
        let mut out = vec![0u8; (w as usize) * (h as usize) * 4];
        for y in 0..h {
            for x in 0..w {
                let off = ((y * w + x) as usize) * 4;
                out[off] = ((x as u8).wrapping_add(seed)).wrapping_mul(3);
                out[off + 1] = ((y as u8).wrapping_add(seed)).wrapping_mul(5);
                out[off + 2] = ((x ^ y) as u8).wrapping_add(seed);
                out[off + 3] = 255;
            }
        }
        out
    }

    #[test]
    fn text_ram_and_disk_tiering_keeps_only_two_newest_in_ram() {
        let dir = unique_test_dir("text_tier");
        {
            let mut spool = ClipSpool::with_dir(dir.clone(), 1_000_000);
            for i in 1..=5 {
                let full = format!("Clipboard note #{i}: {}", "alpha ".repeat(40));
                assert!(spool.push_text(full, format!("12:0{i}")));
            }
            assert_eq!(spool.len(), 5);

            // Index 0 = note #5 (newest), 1 = note #4 -> InRam
            for idx in 0..2 {
                match &spool[idx].data {
                    ClipData::Text { storage, .. } => {
                        assert!(
                            matches!(storage, TextStorage::InRam(_)),
                            "entry {idx} must be InRam"
                        );
                    }
                    _ => panic!("expected text entry at {idx}"),
                }
            }
            // Index 2, 3, 4 = notes #3, #2, #1 -> OnDisk with real .utf8 files
            for idx in 2..5 {
                match &spool[idx].data {
                    ClipData::Text {
                        storage: TextStorage::OnDisk(p),
                        ..
                    } => {
                        assert!(p.is_file(), "spilled text file must exist: {}", p.display());
                        assert_eq!(p.extension().and_then(|e| e.to_str()), Some("utf8"));
                    }
                    other => panic!("entry {idx} must be OnDisk, got {other:?}"),
                }
            }

            // Full text retrieval matches verbatim for all 5 entries
            for idx in 0..5 {
                let expected_num = 5 - idx;
                let expected = format!("Clipboard note #{expected_num}: {}", "alpha ".repeat(40));
                assert_eq!(spool.get_text(idx).unwrap(), expected);
            }
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn image_ram_and_disk_tiering_keeps_only_one_newest_in_ram() {
        let dir = unique_test_dir("image_tier");
        {
            let mut spool = ClipSpool::with_dir(dir.clone(), 1_000_000);
            let img1 = synthetic_bgra(64, 48, 10);
            let img2 = synthetic_bgra(64, 48, 40);
            let img3 = synthetic_bgra(64, 48, 90);

            assert!(spool.push_image(64, 48, img1.clone(), "10:01".into()));
            assert!(spool.push_image(64, 48, img2.clone(), "10:02".into()));
            assert!(spool.push_image(64, 48, img3.clone(), "10:03".into()));
            assert_eq!(spool.len(), 3);

            // Entry 0 (img3) must be InRamPng (compact compressed PNG, not raw BGRA!)
            match &spool[0].data {
                ClipData::Image {
                    storage: ImageStorage::InRamPng(buf),
                    thumb_w,
                    thumb_h,
                    thumb_pbgra,
                    ..
                } => {
                    assert_eq!(&buf[..8], b"\x89PNG\r\n\x1a\n", "in-RAM image must be PNG-encoded");
                    assert!(
                        buf.len() < 64 * 48 * 4,
                        "compressed PNG ({} B) must be smaller than raw BGRA ({} B)",
                        buf.len(),
                        64 * 48 * 4
                    );
                    assert!(*thumb_w > 0 && *thumb_w <= THUMB_MAX_W);
                    assert!(*thumb_h > 0 && *thumb_h <= THUMB_MAX_H);
                    assert_eq!(thumb_pbgra.len(), (*thumb_w * *thumb_h * 4) as usize);
                }
                other => panic!("newest image must be InRamPng, got {other:?}"),
            }

            // Entries 1 (img2) and 2 (img1) must be OnDisk as .png
            for idx in 1..3 {
                match &spool[idx].data {
                    ClipData::Image {
                        storage: ImageStorage::OnDisk(p),
                        ..
                    } => {
                        assert!(p.is_file(), "spilled png must exist: {}", p.display());
                        assert_eq!(p.extension().and_then(|e| e.to_str()), Some("png"));
                    }
                    other => panic!("older image {idx} must be OnDisk, got {other:?}"),
                }
            }

            // Pixel-identical round-trip for both InRam and OnDisk images
            assert_eq!(spool.get_image_bgra(0).unwrap(), (img3, 64, 48));
            assert_eq!(spool.get_image_bgra(1).unwrap(), (img2, 64, 48));
            assert_eq!(spool.get_image_bgra(2).unwrap(), (img1, 64, 48));
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn mixed_text_and_image_tiering_enforces_exact_ram_caps() {
        let dir = unique_test_dir("mixed_tier");
        {
            let mut spool = ClipSpool::with_dir(dir.clone(), 1_000_000);
            spool.push_text("text-1".into(), "09:01".into());
            spool.push_image(32, 24, synthetic_bgra(32, 24, 1), "09:02".into());
            spool.push_text("text-2".into(), "09:03".into());
            spool.push_image(32, 24, synthetic_bgra(32, 24, 2), "09:04".into());
            spool.push_text("text-3".into(), "09:05".into());
            spool.push_image(32, 24, synthetic_bgra(32, 24, 3), "09:06".into());
            spool.push_text("text-4".into(), "09:07".into());

            assert_eq!(spool.len(), 7);

            let texts_in_ram = spool
                .iter()
                .filter(|e| {
                    matches!(
                        e.data,
                        ClipData::Text {
                            storage: TextStorage::InRam(_),
                            ..
                        }
                    )
                })
                .count();
            let texts_on_disk = spool
                .iter()
                .filter(|e| {
                    matches!(
                        e.data,
                        ClipData::Text {
                            storage: TextStorage::OnDisk(_),
                            ..
                        }
                    )
                })
                .count();
            let imgs_in_ram = spool
                .iter()
                .filter(|e| {
                    matches!(
                        e.data,
                        ClipData::Image {
                            storage: ImageStorage::InRamPng(_),
                            ..
                        }
                    )
                })
                .count();
            let imgs_on_disk = spool
                .iter()
                .filter(|e| {
                    matches!(
                        e.data,
                        ClipData::Image {
                            storage: ImageStorage::OnDisk(_),
                            ..
                        }
                    )
                })
                .count();

            assert_eq!(texts_in_ram, 2);
            assert_eq!(texts_on_disk, 2);
            assert_eq!(imgs_in_ram, 1);
            assert_eq!(imgs_on_disk, 2);
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn reboot_auto_wipes_spool_while_same_boot_reloads_cleanly() {
        let dir = unique_test_dir("reboot_and_reload");
        let img_a = synthetic_bgra(48, 32, 7);
        let img_b = synthetic_bgra(48, 32, 77);

        // Session 1 (boot epoch = 1_000_000)
        {
            let mut spool = ClipSpool::with_dir(dir.clone(), 1_000_000);
            spool.push_text("first text".into(), "11:01".into());
            spool.push_text("second text".into(), "11:02".into());
            spool.push_text("third text".into(), "11:03".into());
            spool.push_image(48, 32, img_a.clone(), "11:04".into());
            spool.push_image(48, 32, img_b.clone(), "11:05".into());
        } // Drop flushes in-RAM entries to disk for same-boot restart

        // Session 2: same OS boot (within 120s drift tolerance) -> reloads everything cleanly!
        {
            let spool = ClipSpool::with_dir(dir.clone(), 1_000_010);
            assert_eq!(spool.len(), 5);
            assert_eq!(spool.get_image_bgra(0).unwrap(), (img_b.clone(), 48, 32));
            assert_eq!(spool.get_image_bgra(1).unwrap(), (img_a.clone(), 48, 32));
            assert_eq!(spool.get_text(2).unwrap(), "third text");
            assert_eq!(spool.get_text(3).unwrap(), "second text");
            assert_eq!(spool.get_text(4).unwrap(), "first text");

            // Verify RAM limits are still strictly enforced after reload!
            assert!(matches!(
                spool[0].data,
                ClipData::Image {
                    storage: ImageStorage::InRamPng(_),
                    ..
                }
            ));
            assert!(matches!(
                spool[1].data,
                ClipData::Image {
                    storage: ImageStorage::OnDisk(_),
                    ..
                }
            ));
            assert!(matches!(
                spool[2].data,
                ClipData::Text {
                    storage: TextStorage::InRam(_),
                    ..
                }
            ));
            assert!(matches!(
                spool[3].data,
                ClipData::Text {
                    storage: TextStorage::InRam(_),
                    ..
                }
            ));
            assert!(matches!(
                spool[4].data,
                ClipData::Text {
                    storage: TextStorage::OnDisk(_),
                    ..
                }
            ));
        }

        // Session 3: simulated OS reboot (boot epoch jumped by +5000s > 120s) -> auto-wipes!
        {
            let spool = ClipSpool::with_dir(dir.clone(), 1_005_000);
            assert!(spool.is_empty(), "spool must be wiped after OS reboot");
            let remaining: Vec<String> = std::fs::read_dir(&dir)
                .unwrap()
                .flatten()
                .map(|e| e.file_name().to_string_lossy().into_owned())
                .collect();
            assert_eq!(remaining, vec![BOOT_META_FILE.to_string()]);
        }

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn clear_wipes_ram_and_spooled_files_but_keeps_boot_meta() {
        let dir = unique_test_dir("clear_test");
        {
            let mut spool = ClipSpool::with_dir(dir.clone(), 1_000_000);
            for i in 0..4 {
                spool.push_text(format!("item {i}"), "12:00".into());
            }
            spool.push_image(24, 24, synthetic_bgra(24, 24, 1), "12:01".into());
            spool.push_image(24, 24, synthetic_bgra(24, 24, 2), "12:02".into());
            spool.clear();
            assert!(spool.is_empty());

            let files: Vec<String> = std::fs::read_dir(&dir)
                .unwrap()
                .flatten()
                .map(|e| e.file_name().to_string_lossy().into_owned())
                .collect();
            assert_eq!(files, vec![BOOT_META_FILE.to_string()]);
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn item_count_limit_auto_evicts_oldest_entries_and_deletes_disk_files() {
        let dir = unique_test_dir("item_limit_evict");
        {
            let mut spool = ClipSpool::with_limits(dir.clone(), 1_000_000, 5, MAX_SPOOL_BYTES);
            for i in 1..=8 {
                spool.push_text(format!("entry-{i}"), format!("13:0{i}"));
            }
            assert_eq!(spool.len(), 5);
            // Newest 5 retained: 8, 7 (InRam), 6, 5, 4 (OnDisk); entries 1, 2, 3 evicted!
            assert_eq!(spool.get_text(0).unwrap(), "entry-8");
            assert_eq!(spool.get_text(4).unwrap(), "entry-4");

            let utf8_files: Vec<String> = std::fs::read_dir(&dir)
                .unwrap()
                .flatten()
                .map(|e| e.file_name().to_string_lossy().into_owned())
                .filter(|n| n.ends_with(".utf8"))
                .collect();
            assert_eq!(
                utf8_files.len(),
                3,
                "evicted oldest .utf8 files must be deleted immediately: {utf8_files:?}"
            );
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn disk_byte_limit_auto_evicts_oldest_spilled_files() {
        let dir = unique_test_dir("byte_limit_evict");
        {
            // Each text payload is 1000 bytes. Cap total disk spool to 2500 bytes (at most 2 spilled texts).
            let mut spool = ClipSpool::with_limits(dir.clone(), 1_000_000, 40, 2500);
            for i in 1..=6 {
                let body = format!("{i:04}{}", "x".repeat(996));
                assert_eq!(body.len(), 1000);
                spool.push_text(body, format!("14:0{i}"));
                assert!(
                    spool.total_disk_bytes() <= 2500,
                    "disk spool exceeded byte cap after push {i}: {}",
                    spool.total_disk_bytes()
                );
            }
            // 2 newest in RAM (0 disk bytes) + at most 2 on disk (2000 <= 2500 bytes) = 4 total
            assert_eq!(spool.len(), 4);
            assert_eq!(spool.total_disk_bytes(), 2000);
            assert!(spool.get_text(0).unwrap().starts_with("0006"));
            assert!(spool.get_text(3).unwrap().starts_with("0003"));

            let utf8_files: Vec<String> = std::fs::read_dir(&dir)
                .unwrap()
                .flatten()
                .map(|e| e.file_name().to_string_lossy().into_owned())
                .filter(|n| n.ends_with(".utf8"))
                .collect();
            assert_eq!(utf8_files.len(), 2);
        }

        // Also verify image disk byte-size eviction with noisy incompressible pixels
        let dir_img = unique_test_dir("byte_limit_img_evict");
        {
            // Push 1 spilled image first to measure its exact on-disk size, then cap at 1.5x that size
            let mk_noisy = |w: u32, h: u32, seed: u32| -> Vec<u8> {
                let mut state = seed.wrapping_mul(2_654_435_761) ^ 0x9e37_79b9;
                let mut out = vec![0u8; (w as usize) * (h as usize) * 4];
                for px in out.as_chunks_mut::<4>().0 {
                    state ^= state << 13;
                    state ^= state >> 17;
                    state ^= state << 5;
                    px[0] = (state & 0xFF) as u8;
                    px[1] = ((state >> 8) & 0xFF) as u8;
                    px[2] = ((state >> 16) & 0xFF) as u8;
                    px[3] = 255;
                }
                out
            };

            let mut probe = ClipSpool::with_limits(dir_img.clone(), 1_000_000, 40, MAX_SPOOL_BYTES);
            probe.push_image(64, 48, mk_noisy(64, 48, 1), "15:01".into());
            probe.push_image(64, 48, mk_noisy(64, 48, 2), "15:02".into());
            let one_spilled_bytes = probe.total_disk_bytes();
            assert!(one_spilled_bytes > 1000);
            drop(probe);
            let _ = std::fs::remove_dir_all(&dir_img);

            // Cap disk bytes so only 1 spilled image fits on disk (+ 1 newest image in RAM = 2 total)
            let cap = one_spilled_bytes + (one_spilled_bytes / 3);
            let mut spool = ClipSpool::with_limits(dir_img.clone(), 1_000_000, 40, cap);
            for i in 1..=5u32 {
                spool.push_image(64, 48, mk_noisy(64, 48, i), format!("15:0{i}"));
                assert!(
                    spool.total_disk_bytes() <= cap,
                    "image spool exceeded byte cap after push {i}: {} > {cap}",
                    spool.total_disk_bytes()
                );
            }
            assert_eq!(spool.len(), 2, "must retain 1 InRam + 1 OnDisk image within byte cap");
            let png_files: Vec<String> = std::fs::read_dir(&dir_img)
                .unwrap()
                .flatten()
                .map(|e| e.file_name().to_string_lossy().into_owned())
                .filter(|n| n.ends_with(".png"))
                .collect();
            assert_eq!(png_files.len(), 1, "oldest spilled .png files must be deleted");
        }

        let _ = std::fs::remove_dir_all(&dir);
        let _ = std::fs::remove_dir_all(&dir_img);
    }

    #[test]
    fn oversized_in_ram_png_spills_directly_to_disk_without_exceeding_ram_cap() {
        let dir = unique_test_dir("oversized_png_cap");
        {
            let mut spool = ClipSpool::with_dir(dir.clone(), 1_000_000);
            // Set a tight cap (512 bytes) to exercise the MAX_RAM_IMAGE_PNG_BYTES overflow path deterministically.
            spool.max_ram_image_png_bytes = 512;
            let img = synthetic_bgra(64, 48, 33);
            assert!(spool.push_image(64, 48, img.clone(), "16:00".into()));
            assert_eq!(spool.len(), 1);
            match &spool[0].data {
                ClipData::Image {
                    storage: ImageStorage::OnDisk(p),
                    ..
                } => {
                    assert!(p.is_file(), "oversized PNG must spill straight to disk");
                    assert!(spool[0].disk_bytes > 512);
                }
                other => panic!("oversized newest image must spill to OnDisk, got {other:?}"),
            }
            assert_eq!(spool.get_image_bgra(0).unwrap(), (img, 64, 48));
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn push_text_blocks_secrets_and_raw_jwts_defense_in_depth() {
        let mut spool = ClipSpool::new_for_tests();
        let blocked = [
            "DB_PASSWORD=super_secret_pw\nPORT=5432",
            "Authorization: Bearer sk_live_51Hxyz1234567890abcdef",
            "curl -H \"Authorization: Bearer ya29.a0AfH6SMBx1234567890abcdefghij\" https://api.example.com",
            "ASIAIOSFODNN7EXAMPLE",
            "hf_abcdefghijklmnopqrstuvwxyz12345678",
            "npm_1234567890abcdefghijklmnopqrstuvwxyz",
            "SG.1234567890abcdefghij.1234567890abcdefghijklmno",
            "pypi-AgEIcHlwaS5vcmcCJDEyMzQ1Njc4LTkwYWItY2RlZi0xMjM0",
            "-----END PGP PRIVATE KEY BLOCK-----",
            "postgres://admin:s3cr3t@db:5432/app",
            "eyJhbGciOiJIUzI1NiIsInR5cCI6IkpXVCJ9.eyJzdWIiOiIxMjM0NTY3ODkwIiwiZXhwIjoxOTAwMDAwMDAwfQ.SflKxwRJSMeKKF2QT4fwpMeJf36POk6yJV_adQssw5c",
        ];
        for secret in blocked {
            assert!(
                !spool.push_text(secret.to_string(), "12:00".to_string()),
                "ClipSpool::push_text must refuse secret/JWT: {secret}"
            );
        }
        assert!(spool.is_empty());

        // Safe non-secret text still enters history normally
        assert!(spool.push_text("Hello Pixel Pal!".to_string(), "12:01".to_string()));
        assert_eq!(spool.len(), 1);
        assert_eq!(spool.get_text(0).unwrap(), "Hello Pixel Pal!");
    }

    #[test]
    fn is_safe_filename_enforces_strict_spool_pattern() {
        assert!(is_safe_filename("txt_1.utf8"));
        assert!(is_safe_filename("img_12345678901234567890.png"));
        assert!(is_safe_filename("thumb_42.bin"));

        for bad in [
            "",
            "boot.meta",
            "index.json",
            "BOOT.META",
            "INDEX.JSON",
            ".hidden",
            "../txt_1.utf8",
            "sub/txt_1.utf8",
            "sub\\txt_1.utf8",
            "C:txt_1.utf8",
            "txt_1.utf8:ads",
            "txt_.utf8",
            "txt_123456789012345678901.utf8", // 21 digits
            "txt_abc.utf8",
            "txt_1.txt",
            "img_1.jpg",
            "thumb_1.png",
            "txt_1\u{00E9}.utf8",
            "other_1.utf8",
        ] {
            assert!(!is_safe_filename(bad), "must reject unsafe filename: {bad:?}");
        }
    }

    #[test]
    fn reload_deduplicates_ids_enforces_size_caps_and_filters_secrets() {
        let dir = unique_test_dir("reload_hardening");
        std::fs::create_dir_all(&dir).unwrap();
        let boot = 1_700_000_000i64;
        std::fs::write(dir.join(BOOT_META_FILE), boot.to_string()).unwrap();

        // Valid text file, oversized text file (> 512 KB), and a secret text file
        std::fs::write(dir.join("txt_1.utf8"), "hello safe text").unwrap();
        std::fs::write(dir.join("txt_2.utf8"), "a".repeat(600 * 1024)).unwrap();
        std::fs::write(dir.join("txt_3.utf8"), "postgres://admin:s3cr3t@db:5432/app").unwrap();

        let index = serde_json::json!({
            "next_id": 10,
            "entries": [
                {
                    "kind": "text",
                    "id": 1,
                    "time_str": "10:00",
                    "preview": "hello safe text",
                    "char_count": 15,
                    "hash": 1,
                    "file": "txt_1.utf8"
                },
                {
                    "kind": "text",
                    "id": 1,
                    "time_str": "10:01",
                    "preview": "duplicate id",
                    "char_count": 12,
                    "hash": 1,
                    "file": "txt_1.utf8"
                },
                {
                    "kind": "text",
                    "id": 2,
                    "time_str": "10:02",
                    "preview": "oversized",
                    "char_count": 614400,
                    "hash": 2,
                    "file": "txt_2.utf8"
                },
                {
                    "kind": "text",
                    "id": 3,
                    "time_str": "10:03",
                    "preview": "secret",
                    "char_count": 35,
                    "hash": 3,
                    "file": "txt_3.utf8"
                }
            ]
        });
        std::fs::write(dir.join(INDEX_FILE), serde_json::to_vec(&index).unwrap()).unwrap();

        let spool = ClipSpool::with_dir(dir.clone(), boot);
        assert_eq!(spool.len(), 1, "must keep only unique safe entry within size cap");
        assert_eq!(spool.get_text(0).unwrap(), "hello safe text");
        assert!(!dir.join("txt_3.utf8").exists(), "secret spool file must be deleted on reload");
        drop(spool);

        // Oversized index.json (> 512 KB) must be rejected and wiped cleanly
        std::fs::write(dir.join(INDEX_FILE), vec![b' '; 600 * 1024]).unwrap();
        let spool2 = ClipSpool::with_dir(dir.clone(), boot);
        assert!(spool2.is_empty());
        drop(spool2);

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn decode_png_reader_rejects_oversized_dimensions_before_allocating() {
        // Build a minimal valid PNG header with 10000x10000 dimensions (exceeds MAX_IMAGE_DIM=8192).
        let mut png_bytes = Vec::new();
        png_bytes.extend_from_slice(b"\x89PNG\r\n\x1a\n");
        let mut ihdr = Vec::new();
        ihdr.extend_from_slice(b"IHDR");
        ihdr.extend_from_slice(&10_000u32.to_be_bytes()); // width
        ihdr.extend_from_slice(&10_000u32.to_be_bytes()); // height
        ihdr.push(8); // bit depth
        ihdr.push(6); // RGBA
        ihdr.push(0); // compression
        ihdr.push(0); // filter
        ihdr.push(0); // interlace
        let crc32 = |data: &[u8]| -> u32 {
            let mut crc: u32 = 0xFFFF_FFFF;
            for &b in data {
                crc ^= b as u32;
                for _ in 0..8 {
                    if (crc & 1) != 0 {
                        crc = (crc >> 1) ^ 0xEDB8_8320;
                    } else {
                        crc >>= 1;
                    }
                }
            }
            crc ^ 0xFFFF_FFFF
        };
        png_bytes.extend_from_slice(&13u32.to_be_bytes());
        png_bytes.extend_from_slice(&ihdr);
        png_bytes.extend_from_slice(&crc32(&ihdr).to_be_bytes());
        // Include an empty IDAT chunk so `png::Decoder::read_info()` finishes header parsing.
        png_bytes.extend_from_slice(&0u32.to_be_bytes());
        png_bytes.extend_from_slice(b"IDAT");
        png_bytes.extend_from_slice(&crc32(b"IDAT").to_be_bytes());

        let err = decode_png_reader(std::io::Cursor::new(png_bytes)).unwrap_err();
        assert!(err.contains("dimensions exceed limits"), "unexpected error: {err}");
    }

    #[test]
    fn reload_deduplicates_shared_backing_filenames_across_distinct_ids() {
        let dir = unique_test_dir("reload_dedup_files");
        std::fs::create_dir_all(&dir).unwrap();
        let boot = 1_700_000_000i64;
        std::fs::write(dir.join(BOOT_META_FILE), boot.to_string()).unwrap();

        std::fs::write(dir.join("txt_1.utf8"), "unique text payload").unwrap();
        // Create two valid 2x2 PNG files and one thumb file on disk
        let png_bytes = crate::screenshot::encode_bgra_to_png(&[0xFFu8; 2 * 2 * 4], 2, 2).unwrap();
        std::fs::write(dir.join("img_10.png"), &png_bytes).unwrap();
        std::fs::write(dir.join("img_12.png"), &png_bytes).unwrap();
        let thumb_pbgra = [0xAAu8; 2 * 2 * 4];
        write_thumb_bin(&dir.join("thumb_10.bin"), 2, 2, &thumb_pbgra).unwrap();

        let index = serde_json::json!({
            "next_id": 20,
            "entries": [
                {
                    "kind": "text",
                    "id": 1,
                    "time_str": "10:00",
                    "preview": "first text",
                    "char_count": 19,
                    "hash": 1,
                    "file": "txt_1.utf8"
                },
                {
                    "kind": "text",
                    "id": 2,
                    "time_str": "10:01",
                    "preview": "aliased text",
                    "char_count": 19,
                    "hash": 2,
                    "file": "txt_1.utf8"
                },
                {
                    "kind": "image",
                    "id": 10,
                    "time_str": "10:02",
                    "width": 2,
                    "height": 2,
                    "hash": 10,
                    "file": "img_10.png",
                    "thumb_file": "thumb_10.bin"
                },
                {
                    "kind": "image",
                    "id": 11,
                    "time_str": "10:03",
                    "width": 2,
                    "height": 2,
                    "hash": 11,
                    "file": "img_10.png",
                    "thumb_file": null
                },
                {
                    "kind": "image",
                    "id": 12,
                    "time_str": "10:04",
                    "width": 2,
                    "height": 2,
                    "hash": 12,
                    "file": "img_12.png",
                    "thumb_file": "thumb_10.bin"
                }
            ]
        });
        std::fs::write(dir.join(INDEX_FILE), serde_json::to_vec(&index).unwrap()).unwrap();

        let spool = ClipSpool::with_dir(dir.clone(), boot);
        assert_eq!(
            spool.len(),
            2,
            "entries whose file or thumb_file does not match their id must be rejected on reload"
        );
        assert_eq!(spool.get_text(0).unwrap(), "unique text payload");
        let (_, w, h) = spool.get_image_bgra(1).expect("first image entry loaded");
        assert_eq!((w, h), (2, 2));
        drop(spool);

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn oversized_spilled_image_retains_disk_bytes_across_push_text_and_evicts() {
        let dir = unique_test_dir("oversized_image_retains_disk_bytes");
        {
            // Push an oversized image (spilled immediately to disk because PNG > 64 bytes),
            // then push text items; the image's disk_bytes must NEVER be zeroed and must
            // still count toward max_spool_bytes eviction!
            let mut spool = ClipSpool::with_limits(dir.clone(), 1_000_000, 40, MAX_SPOOL_BYTES);
            spool.max_ram_image_png_bytes = 64;

            let mut state = 0x1234_5678u32;
            let mut noisy = vec![0u8; 32 * 32 * 4];
            for px in noisy.as_chunks_mut::<4>().0 {
                state ^= state << 13;
                state ^= state >> 17;
                state ^= state << 5;
                px[0] = (state & 0xFF) as u8;
                px[1] = ((state >> 8) & 0xFF) as u8;
                px[2] = ((state >> 16) & 0xFF) as u8;
                px[3] = 255;
            }
            assert!(spool.push_image(32, 32, noisy, "10:00".into()));
            let img_disk_bytes = spool.total_disk_bytes();
            assert!(
                img_disk_bytes > 64,
                "oversized image must spill directly to disk with non-zero disk_bytes"
            );

            // Subsequent push_text runs enforce_tiering() while the spilled image is still at image_seen == 0.
            assert!(spool.push_text("first note".into(), "10:01".into()));
            assert_eq!(
                spool.total_disk_bytes(),
                img_disk_bytes,
                "enforce_tiering must NOT zero disk_bytes of an already-OnDisk image"
            );

            // Lower max_spool_bytes below img_disk_bytes + 1 spilled text and push enough texts
            // to spill a text entry; the oldest spilled image at the tail must be evicted!
            spool.max_spool_bytes = img_disk_bytes;
            assert!(spool.push_text("second note".into(), "10:02".into()));
            assert!(spool.push_text("third note spilled to disk".into(), "10:03".into()));
            assert!(
                spool.total_disk_bytes() <= img_disk_bytes,
                "max_spool_bytes cap must evict oldest spilled image when disk_bytes exceeds cap"
            );
            assert!(
                !spool.iter().any(|e| matches!(e.data, ClipData::Image { .. })),
                "tail oversized image must have been evicted to stay within max_spool_bytes"
            );
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn reload_rejects_entries_with_mismatched_filename_or_thumb_id() {
        let dir = unique_test_dir("reload_mismatched_id_files");
        std::fs::create_dir_all(&dir).unwrap();
        let boot = 1_700_000_000i64;
        std::fs::write(dir.join(BOOT_META_FILE), boot.to_string()).unwrap();

        std::fs::write(dir.join("txt_99.utf8"), "mismatched text file").unwrap();
        std::fs::write(dir.join("txt_1.utf8"), "matched text file").unwrap();
        let png_bytes = crate::screenshot::encode_bgra_to_png(&[0xFFu8; 2 * 2 * 4], 2, 2).unwrap();
        std::fs::write(dir.join("img_88.png"), &png_bytes).unwrap();
        std::fs::write(dir.join("img_7.png"), &png_bytes).unwrap();
        let thumb_pbgra = [0xAAu8; 2 * 2 * 4];
        write_thumb_bin(&dir.join("thumb_77.bin"), 2, 2, &thumb_pbgra).unwrap();

        let index = serde_json::json!({
            "next_id": 100,
            "entries": [
                {
                    "kind": "text",
                    "id": 1,
                    "time_str": "10:00",
                    "preview": "good",
                    "char_count": 17,
                    "hash": 1,
                    "file": "txt_1.utf8"
                },
                {
                    "kind": "text",
                    "id": 5,
                    "time_str": "10:01",
                    "preview": "bad txt id",
                    "char_count": 20,
                    "hash": 5,
                    "file": "txt_99.utf8"
                },
                {
                    "kind": "image",
                    "id": 6,
                    "time_str": "10:02",
                    "width": 2,
                    "height": 2,
                    "hash": 6,
                    "file": "img_88.png",
                    "thumb_file": null
                },
                {
                    "kind": "image",
                    "id": 7,
                    "time_str": "10:03",
                    "width": 2,
                    "height": 2,
                    "hash": 7,
                    "file": "img_7.png",
                    "thumb_file": "thumb_77.bin"
                }
            ]
        });
        std::fs::write(dir.join(INDEX_FILE), serde_json::to_vec(&index).unwrap()).unwrap();

        let spool = ClipSpool::with_dir(dir.clone(), boot);
        assert_eq!(
            spool.len(),
            1,
            "only entry with exact id-matching filename must survive reload"
        );
        assert_eq!(spool.get_text(0).unwrap(), "matched text file");
        drop(spool);

        let _ = std::fs::remove_dir_all(&dir);
    }
}
