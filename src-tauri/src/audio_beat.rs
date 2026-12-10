use serde::Serialize;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tauri::{AppHandle, Emitter};
use windows::Win32::Media::Audio::{
    eConsole, eRender, IAudioCaptureClient, IAudioClient, IMMDeviceEnumerator, MMDeviceEnumerator,
    AUDCLNT_BUFFERFLAGS_SILENT, AUDCLNT_SHAREMODE_SHARED, AUDCLNT_STREAMFLAGS_LOOPBACK,
    WAVEFORMATEX, WAVEFORMATEXTENSIBLE,
};
use windows::Win32::System::Com::{
    CoCreateInstance, CoInitializeEx, CoTaskMemFree, CLSCTX_ALL, COINIT_MULTITHREADED,
};

use crate::storage::AppSettings;

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AudioBeatPayload {
    pub level: f32,
    pub bass: f32,
    pub beat: bool,
    pub spike: bool,
    pub bands: [f32; 5],
}

const WAVE_FORMAT_IEEE_FLOAT: u16 = 3;
const WAVE_FORMAT_PCM: u16 = 1;
const WAVE_FORMAT_EXTENSIBLE: u16 = 0xFFFE;

// KSDATAFORMAT_SUBTYPE_IEEE_FLOAT: 00000003-0000-0010-8000-00aa00389b71
fn is_ieee_float_format(fmt: *const WAVEFORMATEX) -> bool {
    unsafe {
        let tag = (*fmt).wFormatTag;
        if tag == WAVE_FORMAT_IEEE_FLOAT {
            return true;
        }
        if tag == WAVE_FORMAT_EXTENSIBLE && (*fmt).cbSize >= 22 {
            let ext = &*(fmt as *const WAVEFORMATEXTENSIBLE);
            let sub = ext.SubFormat;
            return sub.data1 == 3 && sub.data2 == 0 && sub.data3 == 0x10;
        }
        false
    }
}

/// Simple Goertzel filter magnitude for a target frequency over mono samples.
fn goertzel_energy(samples: &[f32], sample_rate: f32, target_hz: f32) -> f32 {
    if samples.is_empty() || sample_rate <= 0.0 {
        return 0.0;
    }
    let n = samples.len().min(512);
    let k = (0.5 + (n as f32) * target_hz / sample_rate).floor();
    let omega = 2.0 * std::f32::consts::PI * k / (n as f32);
    let coeff = 2.0 * omega.cos();
    let mut q1 = 0.0f32;
    let mut q2 = 0.0f32;
    for &s in &samples[..n] {
        let q0 = coeff * q1 - q2 + s;
        q2 = q1;
        q1 = q0;
    }
    let power = (q1 * q1 + q2 * q2 - q1 * q2 * coeff).max(0.0);
    (power.sqrt() / (n as f32) * 4.5).clamp(0.0, 1.0)
}

pub fn spawn_audio_beat_monitor(app: AppHandle, settings: Arc<Mutex<AppSettings>>) {
    std::thread::spawn(move || unsafe {
        let _com_ok = CoInitializeEx(None, COINIT_MULTITHREADED).is_ok();
        loop {
            let enabled = {
                let s = settings.lock().unwrap();
                s.audio_reactive && !s.dnd
            };
            if !enabled {
                std::thread::sleep(Duration::from_millis(400));
                continue;
            }

            if let Err(_) = run_loopback_session(&app, &settings) {
                // Audio device changed or unavailable — retry cleanly after a short pause
                std::thread::sleep(Duration::from_millis(1500));
            }
        }
    });
}

unsafe fn run_loopback_session(
    app: &AppHandle,
    settings: &Arc<Mutex<AppSettings>>,
) -> windows::core::Result<()> {
    let enumerator: IMMDeviceEnumerator =
        CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;
    let device = enumerator.GetDefaultAudioEndpoint(eRender, eConsole)?;
    let audio_client: IAudioClient = device.Activate(CLSCTX_ALL, None)?;

    let mix_fmt = audio_client.GetMixFormat()?;
    if mix_fmt.is_null() {
        return Ok(());
    }

    let channels = (*mix_fmt).nChannels.max(1) as usize;
    let sample_rate = (*mix_fmt).nSamplesPerSec.max(8000) as f32;
    let bits_per_sample = (*mix_fmt).wBitsPerSample;
    let is_float = is_ieee_float_format(mix_fmt);
    let is_pcm16 = !is_float && ((*mix_fmt).wFormatTag == WAVE_FORMAT_PCM || bits_per_sample == 16);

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
    let mut avg_bass: f32 = 0.04;
    let mut avg_level: f32 = 0.04;
    let mut smooth_bands = [0.0f32; 5];
    let mut last_beat = Instant::now() - Duration::from_secs(1);
    let mut last_spike = Instant::now() - Duration::from_secs(5);
    let mut last_emit = Instant::now();
    let mut was_silent = true;

    let band_freqs = [75.0f32, 180.0, 480.0, 1400.0, 4200.0];

    loop {
        std::thread::sleep(Duration::from_millis(33));

        let enabled = {
            let s = settings.lock().unwrap();
            s.audio_reactive && !s.dnd
        };
        if !enabled {
            let _ = audio_client.Stop();
            return Ok(());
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
                if is_float {
                    let slice = std::slice::from_raw_parts(
                        data_ptr as *const f32,
                        frame_count * channels,
                    );
                    for f in 0..frame_count {
                        let mut sum = 0.0f32;
                        for c in 0..channels {
                            sum += slice[f * channels + c];
                        }
                        mono_buf.push(sum / (channels as f32));
                    }
                } else if is_pcm16 && bits_per_sample == 16 {
                    let slice = std::slice::from_raw_parts(
                        data_ptr as *const i16,
                        frame_count * channels,
                    );
                    for f in 0..frame_count {
                        let mut sum = 0.0f32;
                        for c in 0..channels {
                            sum += (slice[f * channels + c] as f32) / 32768.0;
                        }
                        mono_buf.push(sum / (channels as f32));
                    }
                }
            }

            capture.ReleaseBuffer(frames)?;
        }

        if mono_buf.is_empty() {
            if !was_silent && last_emit.elapsed() >= Duration::from_millis(120) {
                was_silent = true;
                smooth_bands = [0.0; 5];
                let _ = app.emit(
                    "audio-beat",
                    AudioBeatPayload {
                        level: 0.0,
                        bass: 0.0,
                        beat: false,
                        spike: false,
                        bands: [0.0; 5],
                    },
                );
                last_emit = Instant::now();
            }
            continue;
        }

        // RMS level
        let mut sq_sum = 0.0f32;
        for &s in &mono_buf {
            sq_sum += s * s;
        }
        let rms = (sq_sum / (mono_buf.len() as f32)).sqrt();
        let level = (rms * 3.8).clamp(0.0, 1.0);

        if level < 0.012 {
            if !was_silent && last_emit.elapsed() >= Duration::from_millis(120) {
                was_silent = true;
                smooth_bands = [0.0; 5];
                let _ = app.emit(
                    "audio-beat",
                    AudioBeatPayload {
                        level: 0.0,
                        bass: 0.0,
                        beat: false,
                        spike: false,
                        bands: [0.0; 5],
                    },
                );
                last_emit = Instant::now();
            }
            continue;
        }

        was_silent = false;

        let mut raw_bands = [0.0f32; 5];
        for (i, &hz) in band_freqs.iter().enumerate() {
            raw_bands[i] = goertzel_energy(&mono_buf, sample_rate, hz);
            // Fast attack, smooth decay
            if raw_bands[i] > smooth_bands[i] {
                smooth_bands[i] = smooth_bands[i] * 0.25 + raw_bands[i] * 0.75;
            } else {
                smooth_bands[i] = smooth_bands[i] * 0.72 + raw_bands[i] * 0.28;
            }
        }

        let bass = (raw_bands[0] * 0.65 + raw_bands[1] * 0.35).clamp(0.0, 1.0);
        let now = Instant::now();

        let beat = bass > 0.20
            && bass > avg_bass * 1.42
            && now.duration_since(last_beat) >= Duration::from_millis(190);
        if beat {
            last_beat = now;
        }

        let spike = level > 0.68
            && avg_level < 0.20
            && now.duration_since(last_spike) >= Duration::from_secs(6);
        if spike {
            last_spike = now;
        }

        avg_bass = avg_bass * 0.88 + bass * 0.12;
        avg_level = avg_level * 0.92 + level * 0.08;

        if last_emit.elapsed() >= Duration::from_millis(38) || beat || spike {
            last_emit = now;
            let _ = app.emit(
                "audio-beat",
                AudioBeatPayload {
                    level,
                    bass,
                    beat,
                    spike,
                    bands: smooth_bands,
                },
            );
        }
    }
}
