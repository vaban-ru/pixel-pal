//! Lightweight in-memory PCM chime synthesizer + native custom notification sound playback.
//! Windows uses PlaySoundW + Media Foundation (IMFSourceReader) with a pure-Rust PCM WAV fast path.
//! Zero background audio threads and zero idle RAM.

use std::f32::consts::TAU;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::SystemTime;
#[cfg(windows)]
use windows::core::PCWSTR;
#[cfg(windows)]
use windows::Win32::Media::Audio::{PlaySoundW, SND_ASYNC, SND_MEMORY, SND_NODEFAULT};

const SAMPLE_RATE: u32 = 22050;
const MAX_CUSTOM_SOUND_SECS: usize = 15;
const MAX_CUSTOM_SOUND_BYTES: u64 = 16 * 1024 * 1024;
const MAX_DECODED_PCM_SAMPLES: usize = 48_000 * 2 * MAX_CUSTOM_SOUND_SECS;
#[cfg(windows)]
const MAX_MF_READ_ITERATIONS: usize = 4_096;
#[cfg(windows)]
const MAX_CONSECUTIVE_EMPTY_SAMPLES: usize = 32;

fn validate_custom_sound_size(file_len: u64) -> Result<(), String> {
    if file_len == 0 {
        return Err("Audio file is empty".to_string());
    }
    if file_len > MAX_CUSTOM_SOUND_BYTES {
        return Err(format!(
            "Audio file is too large (max {} MB)",
            MAX_CUSTOM_SOUND_BYTES / (1024 * 1024)
        ));
    }
    Ok(())
}

static LAST_WAV: Mutex<Vec<u8>> = Mutex::new(Vec::new());

struct CachedCustomSound {
    path: PathBuf,
    modified: Option<SystemTime>,
    file_len: u64,
    sample_rate: u32,
    channels: u16,
    pcm_i16: Vec<i16>,
}

static CUSTOM_SOUND_CACHE: Mutex<Option<CachedCustomSound>> = Mutex::new(None);

#[derive(Clone, Copy)]
enum Wave {
    Sine,
    Triangle,
    Noise,
}

struct Tone {
    freq: f32,
    freq_end: f32,
    start_sec: f32,
    dur_sec: f32,
    attack_sec: f32,
    wave: Wave,
    gain: f32,
}

impl Tone {
    const fn fixed(freq: f32, start_sec: f32, dur_sec: f32, wave: Wave, gain: f32) -> Self {
        Self {
            freq,
            freq_end: freq,
            start_sec,
            dur_sec,
            attack_sec: 0.015,
            wave,
            gain,
        }
    }

    const fn sweep(
        freq: f32,
        freq_end: f32,
        start_sec: f32,
        dur_sec: f32,
        attack_sec: f32,
        wave: Wave,
        gain: f32,
    ) -> Self {
        Self {
            freq,
            freq_end,
            start_sec,
            dur_sec,
            attack_sec,
            wave,
            gain,
        }
    }
}

fn build_wav(tones: &[Tone], volume: u32) -> Vec<u8> {
    let total_sec = tones
        .iter()
        .map(|t| t.start_sec + t.dur_sec + 0.03)
        .fold(0.1f32, f32::max);
    let num_samples = (total_sec * SAMPLE_RATE as f32).ceil() as usize;
    let mut mix = vec![0.0f32; num_samples];

    for t in tones {
        let start_i = (t.start_sec * SAMPLE_RATE as f32) as usize;
        let len_i = ((t.dur_sec + 0.02) * SAMPLE_RATE as f32) as usize;
        let attack_sec = t.attack_sec.max(0.0005);
        let attack_i = (attack_sec * SAMPLE_RATE as f32).max(1.0);
        let mut phase = 0.0f32;
        let mut lfsr: u32 = 0xACE1_1337;
        for k in 0..len_i {
            let idx = start_i + k;
            if idx >= num_samples {
                break;
            }
            let local_t = k as f32 / SAMPLE_RATE as f32;
            let env = if (k as f32) < attack_i {
                k as f32 / attack_i
            } else {
                let decay_t = (local_t - attack_sec).max(0.0) / t.dur_sec.max(0.01);
                (1.0 - decay_t).clamp(0.0, 1.0).powf(2.2)
            };
            let raw = match t.wave {
                Wave::Noise => {
                    lfsr ^= lfsr << 13;
                    lfsr ^= lfsr >> 17;
                    lfsr ^= lfsr << 5;
                    (lfsr as f32 / u32::MAX as f32) * 2.0 - 1.0
                }
                Wave::Sine | Wave::Triangle => {
                    let frac = (local_t / t.dur_sec.max(0.001)).clamp(0.0, 1.0);
                    let inst_freq = t.freq + (t.freq_end - t.freq) * frac;
                    let sample = match t.wave {
                        Wave::Sine => (phase * TAU).sin(),
                        Wave::Triangle => 4.0 * (phase - 0.5).abs() - 1.0,
                        Wave::Noise => 0.0,
                    };
                    phase = (phase + inst_freq / SAMPLE_RATE as f32).fract();
                    sample
                }
            };
            mix[idx] += raw * env * t.gain;
        }
    }

    let data_bytes = (num_samples * 2) as u32;
    let file_size = 36 + data_bytes;
    let mut wav = Vec::with_capacity((44 + data_bytes) as usize);
    wav.extend_from_slice(b"RIFF");
    wav.extend_from_slice(&file_size.to_le_bytes());
    wav.extend_from_slice(b"WAVE");
    wav.extend_from_slice(b"fmt ");
    wav.extend_from_slice(&16u32.to_le_bytes());
    wav.extend_from_slice(&1u16.to_le_bytes()); // PCM
    wav.extend_from_slice(&1u16.to_le_bytes()); // mono
    wav.extend_from_slice(&SAMPLE_RATE.to_le_bytes());
    wav.extend_from_slice(&(SAMPLE_RATE * 2).to_le_bytes());
    wav.extend_from_slice(&2u16.to_le_bytes());
    wav.extend_from_slice(&16u16.to_le_bytes());
    wav.extend_from_slice(b"data");
    wav.extend_from_slice(&data_bytes.to_le_bytes());
    let gain = volume.min(100) as f32 / 100.0;
    for s in mix {
        let clamped = (s.clamp(-0.98, 0.98) * 32767.0 * gain) as i16;
        wav.extend_from_slice(&clamped.to_le_bytes());
    }
    wav
}

fn write_pcm_wav(dst: &mut Vec<u8>, sample_rate: u32, channels: u16, pcm_i16: &[i16], volume: u8) {
    let ch = channels.clamp(1, 2);
    let data_bytes = (pcm_i16.len() * 2) as u32;
    let file_size = 36u32.saturating_add(data_bytes);
    let byte_rate = sample_rate.saturating_mul(ch as u32).saturating_mul(2);
    let block_align = ch * 2;
    dst.clear();
    dst.reserve((44 + data_bytes) as usize);
    dst.extend_from_slice(b"RIFF");
    dst.extend_from_slice(&file_size.to_le_bytes());
    dst.extend_from_slice(b"WAVE");
    dst.extend_from_slice(b"fmt ");
    dst.extend_from_slice(&16u32.to_le_bytes());
    dst.extend_from_slice(&1u16.to_le_bytes()); // PCM
    dst.extend_from_slice(&ch.to_le_bytes());
    dst.extend_from_slice(&sample_rate.to_le_bytes());
    dst.extend_from_slice(&byte_rate.to_le_bytes());
    dst.extend_from_slice(&block_align.to_le_bytes());
    dst.extend_from_slice(&16u16.to_le_bytes());
    dst.extend_from_slice(b"data");
    dst.extend_from_slice(&data_bytes.to_le_bytes());
    let gain = volume.min(100) as f32 / 100.0;
    for &s in pcm_i16 {
        let scaled = ((s as f32) * gain).round().clamp(i16::MIN as f32, i16::MAX as f32) as i16;
        dst.extend_from_slice(&scaled.to_le_bytes());
    }
}

/// Fast pure-Rust decoder for standard 8-bit or 16-bit PCM `.wav` files (capped at 15 seconds).
fn decode_pcm_wav_bytes(data: &[u8]) -> Option<(u32, u16, Vec<i16>)> {
    if data.len() < 44 || &data[0..4] != b"RIFF" || &data[8..12] != b"WAVE" {
        return None;
    }
    let mut pos = 12usize;
    let mut audio_fmt: u16 = 0;
    let mut channels: u16 = 0;
    let mut sample_rate: u32 = 0;
    let mut bits_per_sample: u16 = 0;
    let mut raw_data: Option<&[u8]> = None;

    while pos + 8 <= data.len() {
        let id = &data[pos..pos + 4];
        let size = u32::from_le_bytes(data[pos + 4..pos + 8].try_into().ok()?) as usize;
        let payload_start = pos + 8;
        let payload_end = payload_start.saturating_add(size).min(data.len());
        if id == b"fmt " && payload_end - payload_start >= 16 {
            let fmt = &data[payload_start..payload_end];
            audio_fmt = u16::from_le_bytes([fmt[0], fmt[1]]);
            channels = u16::from_le_bytes([fmt[2], fmt[3]]);
            sample_rate = u32::from_le_bytes([fmt[4], fmt[5], fmt[6], fmt[7]]);
            bits_per_sample = u16::from_le_bytes([fmt[14], fmt[15]]);
        } else if id == b"data" {
            raw_data = Some(&data[payload_start..payload_end]);
        }
        // Chunks are word-aligned
        pos = payload_start.saturating_add(size).saturating_add(size & 1);
    }

    if audio_fmt != 1
        || !(1..=2).contains(&channels)
        || !(8_000..=192_000).contains(&sample_rate)
        || !matches!(bits_per_sample, 8 | 16)
    {
        return None;
    }
    let bytes = raw_data?;
    let max_samples = (sample_rate as usize)
        .saturating_mul(channels as usize)
        .saturating_mul(MAX_CUSTOM_SOUND_SECS)
        .min(MAX_DECODED_PCM_SAMPLES);
    let mut pcm = Vec::new();
    match bits_per_sample {
        16 => {
            let count = (bytes.len() / 2).min(max_samples);
            pcm.reserve(count);
            for chunk in bytes.as_chunks::<2>().0.iter().take(count) {
                pcm.push(i16::from_le_bytes([chunk[0], chunk[1]]));
            }
        }
        8 => {
            let count = bytes.len().min(max_samples);
            pcm.reserve(count);
            for &b in bytes.iter().take(count) {
                pcm.push(((b as i16) - 128) << 8);
            }
        }
        _ => return None,
    }
    if pcm.is_empty() {
        None
    } else {
        Some((sample_rate, channels, pcm))
    }
}

#[cfg(windows)]
fn decode_with_media_foundation(path: &Path) -> Result<(u32, u16, Vec<i16>), String> {
    use std::os::windows::ffi::OsStrExt;
    use windows::Win32::Foundation::{S_FALSE, S_OK};
    use windows::Win32::Media::MediaFoundation::{
        IMFMediaType, IMFSourceReader, MFAudioFormat_PCM, MFCreateMediaType,
        MFCreateSourceReaderFromURL, MFMediaType_Audio, MFShutdown, MFStartup,
        MF_MT_AUDIO_BITS_PER_SAMPLE, MF_MT_AUDIO_NUM_CHANNELS, MF_MT_AUDIO_SAMPLES_PER_SECOND,
        MF_MT_MAJOR_TYPE, MF_MT_SUBTYPE, MF_SOURCE_READERF_CURRENTMEDIATYPECHANGED,
        MF_SOURCE_READERF_ENDOFSTREAM, MF_SOURCE_READERF_ERROR, MF_SOURCE_READERF_STREAMTICK,
        MF_SOURCE_READER_ALL_STREAMS, MF_SOURCE_READER_FIRST_AUDIO_STREAM, MF_VERSION,
        MFSTARTUP_LITE,
    };
    use windows::Win32::System::Com::{CoInitializeEx, CoUninitialize, COINIT_MULTITHREADED};

    let wide: Vec<u16> = path
        .as_os_str()
        .encode_wide()
        .chain(std::iter::once(0))
        .collect();

    unsafe {
        let hr = CoInitializeEx(None, COINIT_MULTITHREADED);
        let com_owned = hr == S_OK || hr == S_FALSE;
        struct ComGuard(bool);
        impl Drop for ComGuard {
            fn drop(&mut self) {
                if self.0 {
                    unsafe {
                        CoUninitialize();
                    }
                }
            }
        }
        let _com = ComGuard(com_owned);

        MFStartup(MF_VERSION, MFSTARTUP_LITE)
            .map_err(|e| format!("MFStartup failed: {e}"))?;
        struct MfGuard;
        impl Drop for MfGuard {
            fn drop(&mut self) {
                unsafe {
                    let _ = MFShutdown();
                }
            }
        }
        let _mf = MfGuard;

        let reader: IMFSourceReader = MFCreateSourceReaderFromURL(PCWSTR(wide.as_ptr()), None)
            .map_err(|e| format!("Failed to open audio file: {e}"))?;
        let _ = reader.SetStreamSelection(MF_SOURCE_READER_ALL_STREAMS.0 as u32, false);
        reader
            .SetStreamSelection(MF_SOURCE_READER_FIRST_AUDIO_STREAM.0 as u32, true)
            .map_err(|e| format!("No audio stream found: {e}"))?;

        let partial: IMFMediaType =
            MFCreateMediaType().map_err(|e| format!("MFCreateMediaType failed: {e}"))?;
        partial
            .SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Audio)
            .map_err(|e| e.to_string())?;
        partial
            .SetGUID(&MF_MT_SUBTYPE, &MFAudioFormat_PCM)
            .map_err(|e| e.to_string())?;
        partial
            .SetUINT32(&MF_MT_AUDIO_BITS_PER_SAMPLE, 16)
            .map_err(|e| e.to_string())?;

        reader
            .SetCurrentMediaType(
                MF_SOURCE_READER_FIRST_AUDIO_STREAM.0 as u32,
                None,
                &partial,
            )
            .map_err(|e| format!("Unsupported audio format: {e}"))?;

        let actual: IMFMediaType = reader
            .GetCurrentMediaType(MF_SOURCE_READER_FIRST_AUDIO_STREAM.0 as u32)
            .map_err(|e| format!("GetCurrentMediaType failed: {e}"))?;
        let mut sample_rate = actual
            .GetUINT32(&MF_MT_AUDIO_SAMPLES_PER_SECOND)
            .unwrap_or(44_100)
            .clamp(8_000, 192_000);
        let mut raw_channels = actual
            .GetUINT32(&MF_MT_AUDIO_NUM_CHANNELS)
            .unwrap_or(1)
            .max(1) as usize;
        let mut out_channels: u16 = if raw_channels >= 2 { 2 } else { 1 };
        let mut max_samples = (sample_rate as usize)
            .saturating_mul(out_channels as usize)
            .saturating_mul(MAX_CUSTOM_SOUND_SECS)
            .min(MAX_DECODED_PCM_SAMPLES);

        let mut pcm: Vec<i16> = Vec::new();
        let mut iterations = 0usize;
        let mut consecutive_empty = 0usize;
        while iterations < MAX_MF_READ_ITERATIONS {
            iterations += 1;
            let mut flags = 0u32;
            let mut sample_opt = None;
            reader
                .ReadSample(
                    MF_SOURCE_READER_FIRST_AUDIO_STREAM.0 as u32,
                    0,
                    None,
                    Some(&mut flags),
                    None,
                    Some(&mut sample_opt),
                )
                .map_err(|e| format!("ReadSample failed: {e}"))?;

            if (flags & MF_SOURCE_READERF_ERROR.0 as u32) != 0 {
                return Err("Media Foundation reported stream read error".to_string());
            }
            if (flags & MF_SOURCE_READERF_CURRENTMEDIATYPECHANGED.0 as u32) != 0 {
                let updated: IMFMediaType = reader
                    .GetCurrentMediaType(MF_SOURCE_READER_FIRST_AUDIO_STREAM.0 as u32)
                    .map_err(|e| format!("GetCurrentMediaType after format change failed: {e}"))?;
                let new_sr = updated
                    .GetUINT32(&MF_MT_AUDIO_SAMPLES_PER_SECOND)
                    .map_err(|e| format!("Invalid sample rate after format change: {e}"))?;
                let new_ch = updated
                    .GetUINT32(&MF_MT_AUDIO_NUM_CHANNELS)
                    .map_err(|e| format!("Invalid channel count after format change: {e}"))?
                    as usize;
                if !(8_000..=192_000).contains(&new_sr) || new_ch == 0 {
                    return Err("Unsupported audio stream parameters after format change".to_string());
                }
                let new_out_ch: u16 = if new_ch >= 2 { 2 } else { 1 };
                if pcm.is_empty() {
                    sample_rate = new_sr;
                    raw_channels = new_ch;
                    out_channels = new_out_ch;
                    max_samples = (sample_rate as usize)
                        .saturating_mul(out_channels as usize)
                        .saturating_mul(MAX_CUSTOM_SOUND_SECS)
                        .min(MAX_DECODED_PCM_SAMPLES);
                } else if new_sr != sample_rate || new_out_ch != out_channels {
                    return Err("Audio stream format changed mid-file".to_string());
                } else {
                    raw_channels = new_ch;
                }
            }
            if (flags & MF_SOURCE_READERF_ENDOFSTREAM.0 as u32) != 0 {
                break;
            }
            if (flags & MF_SOURCE_READERF_STREAMTICK.0 as u32) != 0 {
                consecutive_empty += 1;
                if consecutive_empty >= MAX_CONSECUTIVE_EMPTY_SAMPLES {
                    return Err("Audio stream stalled on stream ticks".to_string());
                }
                continue;
            }
            let Some(sample) = sample_opt else {
                consecutive_empty += 1;
                if consecutive_empty >= MAX_CONSECUTIVE_EMPTY_SAMPLES {
                    return Err("Audio decoder returned too many empty samples".to_string());
                }
                continue;
            };
            let buf = sample
                .ConvertToContiguousBuffer()
                .map_err(|e| format!("ConvertToContiguousBuffer failed: {e}"))?;
            let mut ptr: *mut u8 = std::ptr::null_mut();
            let mut cur_len: u32 = 0;
            buf.Lock(&mut ptr, None, Some(&mut cur_len))
                .map_err(|e| format!("Buffer Lock failed: {e}"))?;

            let mut pushed_any = false;
            if !ptr.is_null() && cur_len >= 2 {
                let bytes = std::slice::from_raw_parts(ptr, cur_len as usize);
                let prev_len = pcm.len();
                if raw_channels == out_channels as usize {
                    let rem = max_samples.saturating_sub(pcm.len());
                    for chunk in bytes.as_chunks::<2>().0.iter().take(rem) {
                        pcm.push(i16::from_le_bytes([chunk[0], chunk[1]]));
                    }
                } else {
                    // Downmix >2 channels (e.g. 5.1) to stereo L/R
                    let frame_bytes = raw_channels * 2;
                    for frame in bytes.chunks_exact(frame_bytes) {
                        if pcm.len() + 2 > max_samples {
                            break;
                        }
                        let l = i16::from_le_bytes([frame[0], frame[1]]);
                        let r = i16::from_le_bytes([frame[2], frame[3]]);
                        pcm.push(l);
                        pcm.push(r);
                    }
                }
                pushed_any = pcm.len() > prev_len;
            }
            let _ = buf.Unlock();
            if pushed_any {
                consecutive_empty = 0;
            } else {
                consecutive_empty += 1;
                if consecutive_empty >= MAX_CONSECUTIVE_EMPTY_SAMPLES {
                    return Err("Audio decoder produced no PCM data".to_string());
                }
            }
            if pcm.len() >= max_samples {
                break;
            }
        }

        if pcm.is_empty() {
            return Err("Audio file contains no decodable samples".to_string());
        }
        Ok((sample_rate, out_channels, pcm))
    }
}

fn lookup_cached_custom_sound(
    path: &Path,
    modified: Option<SystemTime>,
    file_len: u64,
) -> Option<(u32, u16, Vec<i16>)> {
    if let Ok(cache) = CUSTOM_SOUND_CACHE.lock() {
        if let Some(ref c) = *cache {
            if c.path == path && c.modified == modified && c.file_len == file_len {
                return Some((c.sample_rate, c.channels, c.pcm_i16.clone()));
            }
        }
    }
    None
}

fn load_or_decode_custom_sound(path: &Path) -> Result<(u32, u16, Vec<i16>), String> {
    let meta = std::fs::metadata(path).map_err(|e| format!("Cannot read sound file: {e}"))?;
    if !meta.is_file() {
        return Err("Custom sound path is not a file".to_string());
    }
    let modified = meta.modified().ok();
    let file_len = meta.len();
    validate_custom_sound_size(file_len)?;

    if let Some(hit) = lookup_cached_custom_sound(path, modified, file_len) {
        return Ok(hit);
    }

    // Fast path for standard 8/16-bit PCM WAV files without invoking Media Foundation.
    let decoded = if path
        .extension()
        .and_then(|e| e.to_str())
        .is_some_and(|ext| ext.eq_ignore_ascii_case("wav"))
    {
        if let Ok(raw) = std::fs::read(path) {
            if let Some(wav) = decode_pcm_wav_bytes(&raw) {
                Ok(wav)
            } else {
                #[cfg(windows)]
                {
                    decode_with_media_foundation(path)
                }
                #[cfg(not(windows))]
                {
                    Err("Unsupported WAV encoding".to_string())
                }
            }
        } else {
            Err("Failed to read WAV file".to_string())
        }
    } else {
        #[cfg(windows)]
        {
            decode_with_media_foundation(path)
        }
        #[cfg(not(windows))]
        {
            if let Ok(raw) = std::fs::read(path) {
                decode_pcm_wav_bytes(&raw)
                    .ok_or_else(|| "Unsupported audio format on this platform".to_string())
            } else {
                Err("Failed to read audio file".to_string())
            }
        }
    }?;

    if let Ok(mut cache) = CUSTOM_SOUND_CACHE.lock() {
        *cache = Some(CachedCustomSound {
            path: path.to_path_buf(),
            modified,
            file_len,
            sample_rate: decoded.0,
            channels: decoded.1,
            pcm_i16: decoded.2.clone(),
        });
    }
    Ok(decoded)
}

#[cfg(not(target_os = "macos"))]
fn dispatch_custom_sound_playback(path: PathBuf, volume: u8) -> bool {
    use std::sync::{mpsc, OnceLock};

    static WORKER_TX: OnceLock<mpsc::SyncSender<(PathBuf, u8)>> = OnceLock::new();
    let tx = WORKER_TX.get_or_init(|| {
        let (tx, rx) = mpsc::sync_channel::<(PathBuf, u8)>(4);
        let _ = std::thread::Builder::new()
            .name("sound-decode".into())
            .stack_size(512 * 1024)
            .spawn(move || {
                while let Ok((p, vol)) = rx.recv() {
                    if let Ok((sr, ch, pcm)) = load_or_decode_custom_sound(&p) {
                        play_pcm_buffer(sr, ch, &pcm, vol);
                    } else {
                        play_sound(SoundKind::Notify, vol as u32);
                    }
                }
            });
        tx
    });
    tx.try_send((path, volume)).is_ok()
}

#[cfg(not(target_os = "macos"))]
const MAX_IN_FLIGHT_VALIDATIONS: usize = 2;
#[cfg(not(target_os = "macos"))]
static IN_FLIGHT_VALIDATIONS: std::sync::atomic::AtomicUsize =
    std::sync::atomic::AtomicUsize::new(0);

#[cfg(not(target_os = "macos"))]
struct ValidationSlotGuard;

#[cfg(not(target_os = "macos"))]
impl ValidationSlotGuard {
    fn try_acquire() -> Option<Self> {
        use std::sync::atomic::Ordering;
        let mut cur = IN_FLIGHT_VALIDATIONS.load(Ordering::Acquire);
        loop {
            if cur >= MAX_IN_FLIGHT_VALIDATIONS {
                return None;
            }
            match IN_FLIGHT_VALIDATIONS.compare_exchange_weak(
                cur,
                cur + 1,
                Ordering::AcqRel,
                Ordering::Acquire,
            ) {
                Ok(_) => return Some(Self),
                Err(next) => cur = next,
            }
        }
    }
}

#[cfg(not(target_os = "macos"))]
impl Drop for ValidationSlotGuard {
    fn drop(&mut self) {
        IN_FLIGHT_VALIDATIONS.fetch_sub(1, std::sync::atomic::Ordering::AcqRel);
    }
}

#[cfg(windows)]
fn play_pcm_buffer(sample_rate: u32, channels: u16, pcm_i16: &[i16], volume: u8) {
    if volume == 0 || pcm_i16.is_empty() {
        return;
    }
    if let Ok(mut slot) = LAST_WAV.lock() {
        unsafe {
            let _ = PlaySoundW(PCWSTR::null(), None, SND_ASYNC);
        }
        write_pcm_wav(&mut slot, sample_rate, channels, pcm_i16, volume);
        if slot.capacity() > 64 * 1024 && slot.capacity() > slot.len().saturating_mul(2) {
            slot.shrink_to_fit();
        }
        let ptr = slot.as_ptr() as *const u16;
        unsafe {
            let _ = PlaySoundW(PCWSTR(ptr), None, SND_MEMORY | SND_ASYNC | SND_NODEFAULT);
        }
    }
}

#[cfg(target_os = "macos")]
fn play_pcm_buffer(sample_rate: u32, channels: u16, pcm_i16: &[i16], volume: u8) {
    if volume == 0 || pcm_i16.is_empty() {
        return;
    }
    let mut wav = Vec::new();
    write_pcm_wav(&mut wav, sample_rate, channels, pcm_i16, volume);
    unsafe {
        extern "C" {
            fn pal_sound(data: *const u8, len: usize);
        }
        pal_sound(wav.as_ptr(), wav.len());
    }
}

#[cfg_attr(not(any(target_os = "macos", test)), allow(dead_code))]
fn sanitize_macos_afplay_path(path: &Path) -> Result<PathBuf, String> {
    let canon = std::fs::canonicalize(path)
        .map_err(|e| format!("Cannot canonicalize sound path: {e}"))?;
    let lossy = canon.as_os_str().to_string_lossy();
    if !canon.is_absolute() || lossy.starts_with('-') {
        return Err("Invalid canonical audio path".to_string());
    }
    #[cfg(target_os = "macos")]
    if !lossy.starts_with('/') {
        return Err("Invalid macOS audio path".to_string());
    }
    Ok(canon)
}

#[cfg_attr(not(any(target_os = "macos", test)), allow(dead_code))]
fn macos_afplay_args(gain: &str, canon: &Path) -> [std::ffi::OsString; 5] {
    [
        std::ffi::OsString::from("-v"),
        std::ffi::OsString::from(gain),
        std::ffi::OsString::from("-t"),
        std::ffi::OsString::from(MAX_CUSTOM_SOUND_SECS.to_string()),
        canon.as_os_str().to_os_string(),
    ]
}

#[cfg(target_os = "macos")]
static ACTIVE_MACOS_AFPLAY: Mutex<Option<std::process::Child>> = Mutex::new(None);

#[cfg(target_os = "macos")]
fn is_supported_macos_audio_file(path: &Path) -> Result<(), String> {
    let meta = std::fs::metadata(path).map_err(|e| format!("Cannot read sound file: {e}"))?;
    if !meta.is_file() {
        return Err("Custom sound file is missing".to_string());
    }
    validate_custom_sound_size(meta.len())?;
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .map(|s| s.to_ascii_lowercase())
        .unwrap_or_default();
    if matches!(ext.as_str(), "wav" | "mp3" | "m4a" | "aiff" | "aif" | "caf" | "flac") {
        Ok(())
    } else {
        Err("Unsupported audio format on macOS".to_string())
    }
}

#[cfg(target_os = "macos")]
fn spawn_macos_afplay(path: &Path, volume: u8) -> Result<(), String> {
    let canon = sanitize_macos_afplay_path(path)?;
    is_supported_macos_audio_file(&canon)?;

    // Terminate and reap any previously playing afplay process so rapid bursts never stack.
    if let Ok(mut slot) = ACTIVE_MACOS_AFPLAY.lock() {
        if let Some(mut prev) = slot.take() {
            let _ = prev.kill();
            let _ = prev.wait();
        }
    }

    let gain = format!("{:.2}", (volume.min(100) as f32) / 100.0);
    let args = macos_afplay_args(&gain, &canon);
    let mut child = std::process::Command::new("/usr/bin/afplay")
        .args(args)
        .spawn()
        .map_err(|e| format!("Failed to spawn afplay: {e}"))?;

    // Briefly probe whether afplay immediately rejected an unreadable/corrupt file (~80 ms max).
    for _ in 0..4 {
        std::thread::sleep(std::time::Duration::from_millis(20));
        match child.try_wait() {
            Ok(Some(status)) => {
                return if status.success() {
                    Ok(())
                } else {
                    Err(format!("afplay failed with status {status}"))
                };
            }
            Ok(None) => {}
            Err(e) => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(format!("afplay status check failed: {e}"));
            }
        }
    }

    if let Ok(mut slot) = ACTIVE_MACOS_AFPLAY.lock() {
        if let Some(mut prev) = slot.replace(child) {
            let _ = prev.kill();
            let _ = prev.wait();
        }
    } else {
        let _ = child.kill();
        let _ = child.wait();
    }
    Ok(())
}

#[cfg(target_os = "macos")]
fn dispatch_macos_afplay_playback(path: PathBuf, volume: u8) -> bool {
    use std::sync::{mpsc, OnceLock};

    static WORKER_TX: OnceLock<mpsc::SyncSender<(PathBuf, u8)>> = OnceLock::new();
    let tx = WORKER_TX.get_or_init(|| {
        let (tx, rx) = mpsc::sync_channel::<(PathBuf, u8)>(4);
        let _ = std::thread::Builder::new()
            .name("macos-afplay".into())
            .stack_size(256 * 1024)
            .spawn(move || {
                while let Ok((p, vol)) = rx.recv() {
                    if spawn_macos_afplay(&p, vol).is_err() {
                        play_sound(SoundKind::Notify, vol as u32);
                    }
                }
            });
        tx
    });
    tx.try_send((path, volume)).is_ok()
}

/// Plays a notification sound: custom audio file if configured and decodable,
/// otherwise falls back cleanly to the built-in 8-bit `SoundKind::Notify` chime.
/// Never decodes or blocks on the UI thread (uses a bounded background worker on both Windows and macOS).
pub fn play_notification_sound(volume: u8, custom_path: &str) {
    if volume == 0 {
        return;
    }
    let trimmed = custom_path.trim();
    if trimmed.is_empty() {
        play_sound(SoundKind::Notify, volume as u32);
        return;
    }
    let path = Path::new(trimmed);
    #[cfg(target_os = "macos")]
    {
        if !dispatch_macos_afplay_playback(path.to_path_buf(), volume) {
            play_sound(SoundKind::Notify, volume as u32);
        }
    }
    #[cfg(not(target_os = "macos"))]
    {
        let Ok(meta) = std::fs::metadata(path) else {
            play_sound(SoundKind::Notify, volume as u32);
            return;
        };
        if !meta.is_file() || validate_custom_sound_size(meta.len()).is_err() {
            play_sound(SoundKind::Notify, volume as u32);
            return;
        }
        if let Some((sr, ch, pcm)) =
            lookup_cached_custom_sound(path, meta.modified().ok(), meta.len())
        {
            play_pcm_buffer(sr, ch, &pcm, volume);
        } else if !dispatch_custom_sound_playback(path.to_path_buf(), volume) {
            play_sound(SoundKind::Notify, volume as u32);
        }
    }
}

/// Validates a custom notification audio file (populating the 1-entry cache) and previews it if `volume > 0`.
/// Media Foundation decoding runs on a bounded MTA worker thread with timeout so the STA UI thread never hangs.
pub fn validate_or_preview_custom_sound(path: &str, volume: u8) -> Result<(), String> {
    let trimmed = path.trim();
    if trimmed.is_empty() {
        return Err("Empty sound path".to_string());
    }
    let p = Path::new(trimmed);
    #[cfg(target_os = "macos")]
    {
        let canon = sanitize_macos_afplay_path(p)?;
        is_supported_macos_audio_file(&canon)?;
        if volume > 0 {
            spawn_macos_afplay(&canon, volume)?;
        }
        return Ok(());
    }
    #[cfg(not(target_os = "macos"))]
    {
        let meta = std::fs::metadata(p).map_err(|e| format!("Cannot read sound file: {e}"))?;
        if !meta.is_file() {
            return Err("Custom sound path is not a file".to_string());
        }
        validate_custom_sound_size(meta.len())?;

        // Fast path: cache hit or pure-Rust PCM WAV (no COM / Media Foundation needed).
        if let Some((sr, ch, pcm)) =
            lookup_cached_custom_sound(p, meta.modified().ok(), meta.len())
        {
            if volume > 0 {
                play_pcm_buffer(sr, ch, &pcm, volume);
            }
            return Ok(());
        }
        if p.extension()
            .and_then(|e| e.to_str())
            .is_some_and(|ext| ext.eq_ignore_ascii_case("wav"))
        {
            if let Ok(raw) = std::fs::read(p) {
                if let Some((sr, ch, pcm)) = decode_pcm_wav_bytes(&raw) {
                    if let Ok(mut cache) = CUSTOM_SOUND_CACHE.lock() {
                        *cache = Some(CachedCustomSound {
                            path: p.to_path_buf(),
                            modified: meta.modified().ok(),
                            file_len: meta.len(),
                            sample_rate: sr,
                            channels: ch,
                            pcm_i16: pcm.clone(),
                        });
                    }
                    if volume > 0 {
                        play_pcm_buffer(sr, ch, &pcm, volume);
                    }
                    return Ok(());
                }
            }
        }

        // Decode non-PCM/compressed formats on a bounded MTA background thread so the STA UI thread cannot hang.
        let slot_guard = ValidationSlotGuard::try_acquire()
            .ok_or_else(|| "Audio preview busy, try again".to_string())?;
        let path_owned = p.to_path_buf();
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::Builder::new()
            .name("sound-validate".into())
            .stack_size(512 * 1024)
            .spawn(move || {
                let _slot = slot_guard;
                let res = load_or_decode_custom_sound(&path_owned);
                let _ = tx.send(res);
            })
            .map_err(|e| format!("Failed to spawn audio validation thread: {e}"))?;

        let (sr, ch, pcm) = match rx.recv_timeout(std::time::Duration::from_secs(3)) {
            Ok(res) => res?,
            Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {
                return Err("Audio decoding timed out".to_string());
            }
            Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => {
                return Err("Audio validation worker terminated".to_string());
            }
        };
        if volume > 0 {
            play_pcm_buffer(sr, ch, &pcm, volume);
        }
        Ok(())
    }
}

#[cfg(windows)]
fn play_tones(volume: u32, tones: &[Tone]) {
    if volume == 0 {
        return;
    }
    let mut wav = build_wav(tones, volume);
    wav.shrink_to_fit();
    if let Ok(mut slot) = LAST_WAV.lock() {
        // Stop any previous async memory sound before dropping its buffer.
        unsafe {
            let _ = PlaySoundW(PCWSTR::null(), None, SND_ASYNC);
        }
        // Replacing *slot drops any previously retained oversized custom-WAV capacity.
        *slot = wav;
        let ptr = slot.as_ptr() as *const u16;
        unsafe {
            let _ = PlaySoundW(PCWSTR(ptr), None, SND_MEMORY | SND_ASYNC | SND_NODEFAULT);
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub enum SoundKind {
    Click,
    Notify,
    Reminder,
    BreakSoft,
    BreakEscalated,
    BounceSoft,
    BounceHard,
    SlimeStick,
    SlimePeel,
}

impl SoundKind {
    pub fn volume(self, settings: &crate::storage::AppSettings) -> u32 {
        if !settings.sound_enabled || settings.dnd {
            return 0;
        }
        match self {
            Self::Click => settings.click_volume,
            Self::Notify | Self::Reminder | Self::BreakSoft | Self::BreakEscalated => {
                settings.notification_volume
            }
            Self::BounceSoft | Self::BounceHard | Self::SlimeStick | Self::SlimePeel => {
                settings.impact_volume
            }
        }
        .min(100)
    }
}

pub fn play_sound(kind: SoundKind, volume: u32) {
    if volume == 0 {
        return;
    }
    match kind {
        SoundKind::Click => play_pet_chirp(volume),
        SoundKind::Notify => play_notification_pop(volume),
        SoundKind::Reminder => play_tones(volume, &[0., 0.12, 0.28].map(|start_sec| {
            Tone::fixed(
                if start_sec > 0.2 { 1174.66 } else { 880. },
                start_sec,
                0.09,
                Wave::Triangle,
                0.29,
            )
        })),
        SoundKind::BreakSoft => play_break_chime(volume, false),
        SoundKind::BreakEscalated => play_break_chime(volume, true),
        SoundKind::BounceSoft => play_bounce_impact(volume, false),
        SoundKind::BounceHard => play_bounce_impact(volume, true),
        SoundKind::SlimeStick => play_slime_stick(volume),
        SoundKind::SlimePeel => play_slime_peel(volume),
    }
}

fn play_slime_stick(volume: u32) {
    play_tones(volume, &[
        Tone::sweep(320.0, 95.0, 0.0, 0.085, 0.002, Wave::Sine, 0.28),
        Tone::sweep(130.0, 260.0, 0.045, 0.075, 0.004, Wave::Sine, 0.20),
        Tone::sweep(0.0, 0.0, 0.0, 0.055, 0.002, Wave::Noise, 0.15),
    ]);
}

fn play_slime_peel(volume: u32) {
    play_tones(volume, &[
        Tone::sweep(170.0, 560.0, 0.0, 0.09, 0.003, Wave::Sine, 0.26),
        Tone::sweep(480.0, 740.0, 0.055, 0.055, 0.002, Wave::Triangle, 0.16),
    ]);
}

fn play_bounce_impact(volume: u32, hard: bool) {
    if hard {
        play_tones(volume, &[
            Tone::sweep(260.0, 68.0, 0.0, 0.11, 0.002, Wave::Triangle, 0.34),
            Tone::sweep(420.0, 165.0, 0.0, 0.048, 0.001, Wave::Sine, 0.16),
            Tone::sweep(0.0, 0.0, 0.0, 0.028, 0.001, Wave::Noise, 0.14),
        ]);
    } else {
        play_tones(volume, &[
            Tone::sweep(210.0, 92.0, 0.0, 0.075, 0.003, Wave::Sine, 0.22),
            Tone::sweep(330.0, 175.0, 0.0, 0.032, 0.002, Wave::Triangle, 0.10),
        ]);
    }
}

fn play_break_chime(volume: u32, escalated: bool) {
    if !escalated {
        play_tones(volume, &[
            Tone::fixed(523.25, 0.0, 0.25, Wave::Sine, 0.28),
            Tone::fixed(659.25, 0.14, 0.35, Wave::Sine, 0.28),
        ]);
    } else {
        play_tones(volume, &[
            Tone::fixed(587.33, 0.0, 0.16, Wave::Triangle, 0.30),
            Tone::fixed(783.99, 0.16, 0.16, Wave::Triangle, 0.30),
            Tone::fixed(587.33, 0.34, 0.22, Wave::Triangle, 0.30),
        ]);
    }
}

fn play_notification_pop(volume: u32) {
    play_tones(volume, &[
        Tone::fixed(740.0, 0.0, 0.11, Wave::Sine, 0.18),
        Tone::fixed(987.77, 0.07, 0.14, Wave::Sine, 0.18),
    ]);
}

fn play_pet_chirp(volume: u32) {
    play_tones(volume, &[
        Tone::fixed(660.0, 0.0, 0.08, Wave::Sine, 0.16),
        Tone::fixed(880.0, 0.06, 0.12, Wave::Sine, 0.16),
    ]);
}

#[cfg(target_os = "macos")]
fn play_tones(volume: u32, tones: &[Tone]) {
    if volume == 0 {
        return;
    }
    let wav = build_wav(tones, volume);
    unsafe { extern "C" { fn pal_sound(data: *const u8, len: usize); }
        pal_sound(wav.as_ptr(), wav.len());
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::storage::AppSettings;

    #[test]
    fn independent_levels_survive_save_and_obey_mute() {
        let settings = AppSettings {
            impact_volume: 0,
            notification_volume: 42,
            click_volume: 120,
            ..AppSettings::default()
        };
        let mut saved: AppSettings =
            serde_json::from_value(serde_json::to_value(settings).unwrap()).unwrap();
        saved.clamp_fields();
        assert_eq!(saved.click_volume, 100);
        use SoundKind::*;
        for (kind, expected) in [
            (BounceSoft, 0), (BounceHard, 0), (SlimeStick, 0), (SlimePeel, 0),
            (Notify, 42), (Reminder, 42), (BreakSoft, 42), (BreakEscalated, 42),
            (Click, 100),
        ] {
            saved.sound_enabled = true;
            saved.dnd = false;
            assert_eq!(kind.volume(&saved), expected);
            saved.dnd = true;
            assert_eq!(kind.volume(&saved), 0);
            saved.dnd = false;
            saved.sound_enabled = false;
            assert_eq!(kind.volume(&saved), 0);
        }
    }

    #[test]
    fn wav_gain_scales_the_final_samples() {
        let tone = [Tone::fixed(440., 0., 0.1, Wave::Sine, 0.6)];
        let peak = |volume| {
            build_wav(&tone, volume)[44..].as_chunks::<2>().0.iter()
                .map(|pair| i16::from_le_bytes([pair[0], pair[1]]).unsigned_abs())
                .max().unwrap()
        };
        assert!(peak(100) > 0);
        assert_eq!(peak(50), peak(100) / 2);
        assert_eq!(peak(0), 0);
    }

    #[test]
    fn custom_pcm_wav_decodes_caches_and_scales_volume() {
        let tone = [Tone::fixed(523.25, 0., 0.08, Wave::Sine, 0.5)];
        let wav = build_wav(&tone, 100);
        let dir = crate::storage::data_dir().unwrap();
        let file = dir.join("test_custom_notify.wav");
        std::fs::write(&file, &wav).unwrap();

        let (sr, ch, pcm) = load_or_decode_custom_sound(&file).expect("decode wav");
        assert_eq!(sr, SAMPLE_RATE);
        assert_eq!(ch, 1);
        assert!(!pcm.is_empty());

        // Validation with volume=0 validates without playing sound
        validate_or_preview_custom_sound(file.to_str().unwrap(), 0).expect("validate wav");
        assert!(validate_or_preview_custom_sound("", 0).is_err());
        assert!(validate_or_preview_custom_sound("Z:\\nonexistent_sound_12345.wav", 0).is_err());

        let mut out_full = Vec::new();
        let mut out_half = Vec::new();
        write_pcm_wav(&mut out_full, sr, ch, &pcm, 100);
        write_pcm_wav(&mut out_half, sr, ch, &pcm, 50);
        let max_sample = |buf: &[u8]| {
            buf[44..]
                .as_chunks::<2>().0.iter()
                .map(|p| i16::from_le_bytes([p[0], p[1]]).unsigned_abs())
                .max()
                .unwrap_or(0)
        };
        assert!(max_sample(&out_full) > 0);
        assert!((max_sample(&out_half) as i32 - (max_sample(&out_full) as i32 / 2)).abs() <= 2);

        let _ = std::fs::remove_file(&file);
    }

    #[test]
    fn custom_sound_size_limit_rejects_empty_and_oversized() {
        assert!(validate_custom_sound_size(0).is_err());
        assert!(validate_custom_sound_size(1).is_ok());
        assert!(validate_custom_sound_size(MAX_CUSTOM_SOUND_BYTES).is_ok());
        assert!(validate_custom_sound_size(MAX_CUSTOM_SOUND_BYTES + 1).is_err());
    }

    #[test]
    fn macos_afplay_path_sanitization_and_args_have_no_double_dash() {
        let dir = crate::storage::data_dir().unwrap();
        let file = dir.join("-leading-dash-sound.wav");
        std::fs::write(&file, b"RIFF").unwrap();

        let canon = sanitize_macos_afplay_path(&file).expect("canonicalize sound file");
        assert!(canon.is_absolute());
        assert!(
            !canon.as_os_str().to_string_lossy().starts_with('-'),
            "canonical path must not start with '-': {canon:?}"
        );

        let args = macos_afplay_args("0.75", &canon);
        assert_eq!(args.len(), 5);
        assert_eq!(args[0], std::ffi::OsStr::new("-v"));
        assert_eq!(args[1], std::ffi::OsStr::new("0.75"));
        assert_eq!(args[2], std::ffi::OsStr::new("-t"));
        assert_eq!(args[3], std::ffi::OsStr::new("15"));
        assert_eq!(args[4], canon.as_os_str());
        assert!(
            !args.iter().any(|a| a == std::ffi::OsStr::new("--")),
            "afplay args must never contain unsupported '--'"
        );

        assert!(sanitize_macos_afplay_path(Path::new("-nonexistent-flag.wav")).is_err());
        let _ = std::fs::remove_file(&file);
    }

    #[cfg(not(target_os = "macos"))]
    #[test]
    fn validation_slot_guard_caps_concurrency() {
        let g1 = ValidationSlotGuard::try_acquire().expect("slot 1");
        let g2 = ValidationSlotGuard::try_acquire().expect("slot 2");
        assert!(
            ValidationSlotGuard::try_acquire().is_none(),
            "must cap concurrent validation workers at MAX_IN_FLIGHT_VALIDATIONS"
        );
        drop(g1);
        let g3 = ValidationSlotGuard::try_acquire().expect("slot freed after drop");
        drop(g2);
        drop(g3);
    }
}
