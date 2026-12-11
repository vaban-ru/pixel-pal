//! Lightweight in-memory PCM chime synthesizer played via Win32 PlaySoundW.
//! Zero background audio threads and zero idle RAM.

use std::f32::consts::TAU;
use std::sync::Mutex;
use windows::core::PCWSTR;
use windows::Win32::Media::Audio::{PlaySoundW, SND_ASYNC, SND_MEMORY, SND_NODEFAULT};

const SAMPLE_RATE: u32 = 22050;

static LAST_WAV: Mutex<Vec<u8>> = Mutex::new(Vec::new());

#[derive(Clone, Copy)]
enum Wave {
    Sine,
    Triangle,
}

struct Tone {
    freq: f32,
    start_sec: f32,
    dur_sec: f32,
    wave: Wave,
    gain: f32,
}

fn build_wav(tones: &[Tone]) -> Vec<u8> {
    let total_sec = tones
        .iter()
        .map(|t| t.start_sec + t.dur_sec + 0.03)
        .fold(0.1f32, f32::max);
    let num_samples = (total_sec * SAMPLE_RATE as f32).ceil() as usize;
    let mut mix = vec![0.0f32; num_samples];

    for t in tones {
        let start_i = (t.start_sec * SAMPLE_RATE as f32) as usize;
        let len_i = ((t.dur_sec + 0.02) * SAMPLE_RATE as f32) as usize;
        let attack_i = (0.015 * SAMPLE_RATE as f32).max(1.0);
        for k in 0..len_i {
            let idx = start_i + k;
            if idx >= num_samples {
                break;
            }
            let local_t = k as f32 / SAMPLE_RATE as f32;
            let env = if (k as f32) < attack_i {
                k as f32 / attack_i
            } else {
                let decay_t = (local_t - 0.015).max(0.0) / t.dur_sec.max(0.01);
                (1.0 - decay_t).clamp(0.0, 1.0).powf(2.2)
            };
            let phase = (local_t * t.freq).fract();
            let raw = match t.wave {
                Wave::Sine => (phase * TAU).sin(),
                Wave::Triangle => 4.0 * (phase - 0.5).abs() - 1.0,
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
    for s in mix {
        let clamped = (s.clamp(-0.98, 0.98) * 32767.0) as i16;
        wav.extend_from_slice(&clamped.to_le_bytes());
    }
    wav
}

fn play_tones(tones: &[Tone]) {
    let wav = build_wav(tones);
    if let Ok(mut slot) = LAST_WAV.lock() {
        // Stop any previous async memory sound before dropping its buffer.
        unsafe {
            let _ = PlaySoundW(PCWSTR::null(), None, SND_ASYNC);
        }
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
    BreakSoft,
    BreakEscalated,
}

pub fn play_sound(kind: SoundKind) {
    match kind {
        SoundKind::Click => play_pet_chirp(),
        SoundKind::Notify => play_notification_pop(),
        SoundKind::BreakSoft => play_break_chime(false),
        SoundKind::BreakEscalated => play_break_chime(true),
    }
}

pub fn play_break_chime(escalated: bool) {
    if !escalated {
        play_tones(&[
            Tone { freq: 523.25, start_sec: 0.0, dur_sec: 0.25, wave: Wave::Sine, gain: 0.28 },
            Tone { freq: 659.25, start_sec: 0.14, dur_sec: 0.35, wave: Wave::Sine, gain: 0.28 },
        ]);
    } else {
        play_tones(&[
            Tone { freq: 587.33, start_sec: 0.0, dur_sec: 0.16, wave: Wave::Triangle, gain: 0.30 },
            Tone { freq: 783.99, start_sec: 0.16, dur_sec: 0.16, wave: Wave::Triangle, gain: 0.30 },
            Tone { freq: 587.33, start_sec: 0.34, dur_sec: 0.22, wave: Wave::Triangle, gain: 0.30 },
        ]);
    }
}

pub fn play_notification_pop() {
    play_tones(&[
        Tone { freq: 740.0, start_sec: 0.0, dur_sec: 0.11, wave: Wave::Sine, gain: 0.18 },
        Tone { freq: 987.77, start_sec: 0.07, dur_sec: 0.14, wave: Wave::Sine, gain: 0.18 },
    ]);
}

pub fn play_pet_chirp() {
    play_tones(&[
        Tone { freq: 660.0, start_sec: 0.0, dur_sec: 0.08, wave: Wave::Sine, gain: 0.16 },
        Tone { freq: 880.0, start_sec: 0.06, dur_sec: 0.12, wave: Wave::Sine, gain: 0.16 },
    ]);
}
