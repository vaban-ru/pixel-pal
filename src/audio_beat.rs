use serde::Serialize;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use windows::Win32::Foundation::{S_FALSE, S_OK};
use windows::Win32::Media::Audio::Endpoints::IAudioMeterInformation;
use windows::Win32::Media::Audio::{
    eConsole, eRender, IAudioCaptureClient, IAudioClient, IMMDevice, IMMDeviceEnumerator,
    MMDeviceEnumerator, AUDCLNT_BUFFERFLAGS_SILENT, AUDCLNT_SHAREMODE_SHARED,
    AUDCLNT_STREAMFLAGS_LOOPBACK, WAVEFORMATEX, WAVEFORMATEXTENSIBLE,
};
use windows::Win32::System::Com::{
    CoCreateInstance, CoInitializeEx, CoTaskMemFree, CLSCTX_ALL, COINIT_MULTITHREADED,
};

use crate::events::{AppEvent, EventBus};
use crate::storage::AppSettings;

include!("beat_detector.rs");

const WAVE_FORMAT_PCM: u16 = 1;
const WAVE_FORMAT_IEEE_FLOAT: u16 = 3;
const WAVE_FORMAT_EXTENSIBLE: u16 = 0xFFFE;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum SampleFormat {
    Float32,
    Pcm16,
    Pcm24,
    Pcm32,
}

impl SampleFormat {
    fn bytes_per_sample(self) -> usize {
        match self {
            Self::Float32 | Self::Pcm32 => 4,
            Self::Pcm16 => 2,
            Self::Pcm24 => 3,
        }
    }
}

// KSDATAFORMAT_SUBTYPE_IEEE_FLOAT: 00000003-0000-0010-8000-00aa00389b71
// KSDATAFORMAT_SUBTYPE_PCM:        00000001-0000-0010-8000-00aa00389b71
fn detect_sample_format(fmt: *const WAVEFORMATEX) -> Option<SampleFormat> {
    if fmt.is_null() {
        return None;
    }
    unsafe {
        let channels = (*fmt).nChannels as usize;
        if channels == 0 {
            return None;
        }
        let tag = (*fmt).wFormatTag;
        let bits = (*fmt).wBitsPerSample;
        let is_float = if tag == WAVE_FORMAT_IEEE_FLOAT {
            true
        } else if tag == WAVE_FORMAT_EXTENSIBLE && (*fmt).cbSize >= 22 {
            let ext = &*(fmt as *const WAVEFORMATEXTENSIBLE);
            let sub = ext.SubFormat;
            sub.data1 == 3 && sub.data2 == 0 && sub.data3 == 0x10
        } else {
            false
        };
        let detected = if is_float && bits == 32 {
            Some(SampleFormat::Float32)
        } else {
            let is_pcm = if tag == WAVE_FORMAT_PCM {
                true
            } else if tag == WAVE_FORMAT_EXTENSIBLE && (*fmt).cbSize >= 22 {
                let ext = &*(fmt as *const WAVEFORMATEXTENSIBLE);
                let sub = ext.SubFormat;
                sub.data1 == 1 && sub.data2 == 0 && sub.data3 == 0x10
            } else {
                false
            };
            if is_pcm {
                match bits {
                    16 => Some(SampleFormat::Pcm16),
                    24 => Some(SampleFormat::Pcm24),
                    32 => Some(SampleFormat::Pcm32),
                    _ => None,
                }
            } else {
                None
            }
        }?;
        let expected_block_align = channels.checked_mul(detected.bytes_per_sample())?;
        if ((*fmt).nBlockAlign as usize) != expected_block_align {
            return None;
        }
        Some(detected)
    }
}

fn decode_interleaved_to_mono(
    bytes: &[u8],
    channels: usize,
    sample_fmt: SampleFormat,
    out: &mut Vec<f32>,
) {
    if channels == 0 {
        return;
    }
    let Some(frame_bytes) = channels.checked_mul(sample_fmt.bytes_per_sample()) else {
        return;
    };
    if frame_bytes == 0 {
        return;
    }
    let inv_ch = 1.0f32 / (channels as f32);
    match sample_fmt {
        SampleFormat::Float32 => {
            for frame in bytes.chunks_exact(frame_bytes) {
                let mut sum = 0.0f32;
                for &sample in frame.as_chunks::<4>().0 {
                    sum += f32::from_le_bytes(sample);
                }
                out.push(sum * inv_ch);
            }
        }
        SampleFormat::Pcm16 => {
            for frame in bytes.chunks_exact(frame_bytes) {
                let mut sum = 0.0f32;
                for &sample in frame.as_chunks::<2>().0 {
                    sum += (i16::from_le_bytes(sample) as f32) / 32768.0;
                }
                out.push(sum * inv_ch);
            }
        }
        SampleFormat::Pcm24 => {
            for frame in bytes.chunks_exact(frame_bytes) {
                let mut sum = 0.0f32;
                for &sample in frame.as_chunks::<3>().0 {
                    let raw = i32::from_le_bytes([0, sample[0], sample[1], sample[2]]) >> 8;
                    sum += (raw as f32) / 8_388_608.0;
                }
                out.push(sum * inv_ch);
            }
        }
        SampleFormat::Pcm32 => {
            for frame in bytes.chunks_exact(frame_bytes) {
                let mut sum = 0.0f32;
                for &sample in frame.as_chunks::<4>().0 {
                    sum += (i32::from_le_bytes(sample) as f32) / 2_147_483_648.0;
                }
                out.push(sum * inv_ch);
            }
        }
    }
}

unsafe fn device_id_string(device: &IMMDevice) -> Option<String> {
    let pw = device.GetId().ok()?;
    let s = pw.to_string().ok();
    CoTaskMemFree(Some(pw.0 as *const _));
    s
}

pub fn spawn_audio_beat_monitor(bus: EventBus, settings: Arc<Mutex<AppSettings>>) {
    let _ = std::thread::Builder::new()
        .name("audio-beat".into())
        .stack_size(256 * 1024)
        .spawn(move || unsafe {
            let hr = CoInitializeEx(None, COINIT_MULTITHREADED);
            let _com_owned = hr == S_OK || hr == S_FALSE;
            loop {
                let enabled = {
                    let s = settings.lock().unwrap();
                    s.audio_reactive && !s.dnd
                };
                if !enabled {
                    std::thread::sleep(Duration::from_millis(500));
                    continue;
                }

                if run_loopback_session(&bus, &settings).is_err() {
                    // Audio device changed or unavailable — retry cleanly after a short pause
                    std::thread::sleep(Duration::from_millis(1500));
                }
            }
        });
}

unsafe fn run_loopback_session(
    bus: &EventBus,
    settings: &Arc<Mutex<AppSettings>>,
) -> windows::core::Result<()> {
    let enumerator: IMMDeviceEnumerator =
        CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;
    let device = enumerator.GetDefaultAudioEndpoint(eRender, eConsole)?;
    let current_dev_id = device_id_string(&device);
    let meter: Option<IAudioMeterInformation> = device.Activate(CLSCTX_ALL, None).ok();
    let audio_client: IAudioClient = device.Activate(CLSCTX_ALL, None)?;

    let mix_fmt = audio_client.GetMixFormat()?;
    if mix_fmt.is_null() {
        std::thread::sleep(Duration::from_millis(1500));
        return Ok(());
    }

    let channels = (*mix_fmt).nChannels.max(1) as usize;
    let sample_rate = (*mix_fmt).nSamplesPerSec.max(8000) as f32;
    let Some(sample_fmt) = detect_sample_format(mix_fmt) else {
        CoTaskMemFree(Some(mix_fmt as *const _));
        std::thread::sleep(Duration::from_millis(1500));
        return Ok(());
    };

    // 50ms buffer duration in 100-nanosecond units
    let hns_duration: i64 = 500_000;
    let init_res = audio_client.Initialize(
        AUDCLNT_SHAREMODE_SHARED,
        AUDCLNT_STREAMFLAGS_LOOPBACK,
        hns_duration,
        0,
        mix_fmt,
        None,
    );
    CoTaskMemFree(Some(mix_fmt as *const _));
    init_res?;

    let capture: IAudioCaptureClient = audio_client.GetService()?;
    audio_client.Start()?;

    let mut mono_buf: Vec<f32> = Vec::with_capacity(2048);
    let mut analyze = beat_detector(bus, sample_rate);
    let mut silent_since: Option<Instant> = None;
    let mut last_dev_check = Instant::now();

    loop {
        let now = Instant::now();
        let deep_idle = silent_since
            .map(|t| now.duration_since(t) >= Duration::from_secs(3))
            .unwrap_or(false);

        let sleep_ms = if deep_idle { 250 } else { 33 };
        std::thread::sleep(Duration::from_millis(sleep_ms));

        let enabled = {
            let s = settings.lock().unwrap();
            s.audio_reactive && !s.dnd
        };
        if !enabled {
            let _ = audio_client.Stop();
            return Ok(());
        }

        // Periodically detect default output device switches (e.g. speakers <-> headphones).
        if deep_idle && last_dev_check.elapsed() >= Duration::from_secs(3) {
            last_dev_check = Instant::now();
            if let Ok(new_dev) = enumerator.GetDefaultAudioEndpoint(eRender, eConsole) {
                let new_id = device_id_string(&new_dev);
                if new_id != current_dev_id {
                    let _ = audio_client.Stop();
                    return Ok(());
                }
            }
        }

        // Fast-wake from silence sleep if endpoint peak meter reports audio again.
        if deep_idle {
            if let Some(ref m) = meter {
                if let Ok(peak) = m.GetPeakValue() {
                    if peak <= 0.0005 {
                        // Drain any stale silent packets and stay in low-CPU sleep mode.
                        // Propagate errors (e.g. AUDCLNT_E_DEVICE_INVALIDATED) so we reconnect immediately.
                        loop {
                            let pkt = capture.GetNextPacketSize()?;
                            if pkt == 0 {
                                break;
                            }
                            let mut ptr: *mut u8 = std::ptr::null_mut();
                            let mut frames: u32 = 0;
                            let mut flags: u32 = 0;
                            capture.GetBuffer(&mut ptr, &mut frames, &mut flags, None, None)?;
                            capture.ReleaseBuffer(frames)?;
                        }
                        analyze(&[]);
                        continue;
                    } else {
                        silent_since = None;
                    }
                }
            }
        }

        mono_buf.clear();

        loop {
            let packet_len = capture.GetNextPacketSize()?;
            if packet_len == 0 {
                break;
            }
            let mut data_ptr: *mut u8 = std::ptr::null_mut();
            let mut frames: u32 = 0;
            let mut flags: u32 = 0;
            capture.GetBuffer(&mut data_ptr, &mut frames, &mut flags, None, None)?;

            let silent = (flags & AUDCLNT_BUFFERFLAGS_SILENT.0 as u32) != 0;
            if !silent && !data_ptr.is_null() && frames > 0 {
                let frame_count = frames as usize;
                if let Some(byte_len) = frame_count
                    .checked_mul(channels)
                    .and_then(|n| n.checked_mul(sample_fmt.bytes_per_sample()))
                {
                    let bytes = std::slice::from_raw_parts(data_ptr, byte_len);
                    decode_interleaved_to_mono(bytes, channels, sample_fmt, &mut mono_buf);
                }
            }

            capture.ReleaseBuffer(frames)?;
        }

        let has_signal = mono_buf.iter().any(|&s| s.abs() > 0.0005);
        if has_signal {
            silent_since = None;
        } else if silent_since.is_none() {
            silent_since = Some(Instant::now());
        }

        analyze(&mono_buf);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn make_wave_format(tag: u16, channels: u16, bits: u16, block_align: u16) -> WAVEFORMATEX {
        WAVEFORMATEX {
            wFormatTag: tag,
            nChannels: channels,
            nSamplesPerSec: 48_000,
            nAvgBytesPerSec: 48_000 * block_align as u32,
            nBlockAlign: block_align,
            wBitsPerSample: bits,
            cbSize: 0,
        }
    }

    #[test]
    fn detect_sample_format_validates_block_align() {
        let ok_f32 = make_wave_format(WAVE_FORMAT_IEEE_FLOAT, 2, 32, 8);
        assert_eq!(detect_sample_format(&ok_f32), Some(SampleFormat::Float32));

        let bad_f32 = make_wave_format(WAVE_FORMAT_IEEE_FLOAT, 2, 32, 4);
        assert_eq!(detect_sample_format(&bad_f32), None);

        let ok_i16 = make_wave_format(WAVE_FORMAT_PCM, 2, 16, 4);
        assert_eq!(detect_sample_format(&ok_i16), Some(SampleFormat::Pcm16));

        let bad_i16 = make_wave_format(WAVE_FORMAT_PCM, 2, 16, 6);
        assert_eq!(detect_sample_format(&bad_i16), None);

        let ok_i32 = make_wave_format(WAVE_FORMAT_PCM, 2, 32, 8);
        assert_eq!(detect_sample_format(&ok_i32), Some(SampleFormat::Pcm32));

        let zero_ch = make_wave_format(WAVE_FORMAT_IEEE_FLOAT, 0, 32, 0);
        assert_eq!(detect_sample_format(&zero_ch), None);
    }

    #[test]
    fn decode_interleaved_to_mono_handles_unaligned_slices_across_formats() {
        // Prefix 1 pad byte so all payload slices are deliberately misaligned for f32/i16/i32.
        let mut f32_buf = vec![0xAAu8];
        f32_buf.extend_from_slice(&0.5f32.to_le_bytes());
        f32_buf.extend_from_slice(&(-0.25f32).to_le_bytes());
        let mut out = Vec::new();
        decode_interleaved_to_mono(&f32_buf[1..], 2, SampleFormat::Float32, &mut out);
        assert_eq!(out.len(), 1);
        assert!((out[0] - 0.125).abs() < 1e-6);

        let mut i16_buf = vec![0xAAu8];
        i16_buf.extend_from_slice(&16384i16.to_le_bytes());
        i16_buf.extend_from_slice(&0i16.to_le_bytes());
        out.clear();
        decode_interleaved_to_mono(&i16_buf[1..], 2, SampleFormat::Pcm16, &mut out);
        assert_eq!(out.len(), 1);
        assert!((out[0] - 0.25).abs() < 1e-5);

        let mut i32_buf = vec![0xAAu8];
        i32_buf.extend_from_slice(&(i32::MAX / 2).to_le_bytes());
        i32_buf.extend_from_slice(&(i32::MAX / 2).to_le_bytes());
        out.clear();
        decode_interleaved_to_mono(&i32_buf[1..], 2, SampleFormat::Pcm32, &mut out);
        assert_eq!(out.len(), 1);
        assert!((out[0] - 0.5).abs() < 1e-5);
    }
}
