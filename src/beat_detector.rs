#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AudioBeatPayload {
    pub level: f32,
    pub bass: f32,
    pub beat: bool,
    pub spike: bool,
    pub bands: [f32; 5],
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
    (power.sqrt() / (n as f32) * 9.0).clamp(0.0, 1.0)
}

fn beat_detector(bus: &EventBus, sample_rate: f32) -> impl FnMut(&[f32]) + '_ {
    let mut avg_bass: f32 = 0.04;
    let mut avg_level: f32 = 0.04;
    let mut smooth_bands = [0.0f32; 5];
    let mut last_beat = Instant::now()
        .checked_sub(Duration::from_secs(1))
        .unwrap_or_else(Instant::now);
    let mut last_spike = Instant::now()
        .checked_sub(Duration::from_secs(5))
        .unwrap_or_else(Instant::now);
    let mut last_emit = Instant::now();
    let mut was_silent = true;

    let band_freqs = [75.0f32, 180.0, 480.0, 1400.0, 4200.0];

    move |mono_buf: &[f32]| {
        if mono_buf.is_empty() {
            if !was_silent && last_emit.elapsed() >= Duration::from_millis(120) {
                was_silent = true;
                smooth_bands = [0.0; 5];
                bus.send(AppEvent::AudioBeat(AudioBeatPayload {
                    level: 0.0,
                    bass: 0.0,
                    beat: false,
                    spike: false,
                    bands: [0.0; 5],
                }));
                last_emit = Instant::now();
            }
            return;
        }

        // RMS level
        let mut sq_sum = 0.0f32;
        for &s in mono_buf {
            sq_sum += s * s;
        }
        let rms = (sq_sum / (mono_buf.len() as f32)).sqrt();
        let level = (rms * 6.5).clamp(0.0, 1.0);

        if level < 0.008 {
            if !was_silent && last_emit.elapsed() >= Duration::from_millis(120) {
                was_silent = true;
                smooth_bands = [0.0; 5];
                bus.send(AppEvent::AudioBeat(AudioBeatPayload {
                    level: 0.0,
                    bass: 0.0,
                    beat: false,
                    spike: false,
                    bands: [0.0; 5],
                }));
                last_emit = Instant::now();
            }
            return;
        }

        was_silent = false;

        let mut raw_bands = [0.0f32; 5];
        for (i, &hz) in band_freqs.iter().enumerate() {
            raw_bands[i] = goertzel_energy(mono_buf, sample_rate, hz);
            // Fast attack, smooth decay
            if raw_bands[i] > smooth_bands[i] {
                smooth_bands[i] = smooth_bands[i] * 0.25 + raw_bands[i] * 0.75;
            } else {
                smooth_bands[i] = smooth_bands[i] * 0.72 + raw_bands[i] * 0.28;
            }
        }

        let bass = (raw_bands[0] * 0.65 + raw_bands[1] * 0.35).clamp(0.0, 1.0);
        let now = Instant::now();

        let beat = bass > 0.06
            && bass > avg_bass * 1.24
            && now.duration_since(last_beat) >= Duration::from_millis(165);
        if beat {
            last_beat = now;
        }

        let spike = level > 0.72
            && avg_level < 0.18
            && now.duration_since(last_spike) >= Duration::from_secs(6);
        if spike {
            last_spike = now;
        }

        avg_bass = avg_bass * 0.86 + bass * 0.14;
        avg_level = avg_level * 0.92 + level * 0.08;

        if last_emit.elapsed() >= Duration::from_millis(38) || beat || spike {
            last_emit = now;
            bus.send(AppEvent::AudioBeat(AudioBeatPayload {
                level,
                bass,
                beat,
                spike,
                bands: smooth_bands,
            }));
        }
    }
}

#[test]
fn detects_a_bass_hit_after_silence() {
    let (bus, rx) = EventBus::new();
    let mut detect = beat_detector(&bus, 48_000.);
    detect(&[]);
    detect(&[0.; 512]);
    let tone: Vec<_> = (0..512)
        .map(|n| (std::f32::consts::TAU * n as f32 / 512.).sin() * 0.3)
        .collect();
    detect(&tone);
    let beats = rx.try_iter().filter_map(|event| match event {
        AppEvent::AudioBeat(payload) if payload.beat => Some(payload),
        _ => None,
    }).collect::<Vec<_>>();
    assert_eq!(beats.len(), 1);
    assert!(beats[0].bands[0] > beats[0].bands[4]);
}
