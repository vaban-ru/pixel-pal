//! Cross-platform system master volume & mute control (Windows WASAPI + macOS CoreAudio).

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct VolumeState {
    pub level: u8,
    pub muted: bool,
}

#[cfg(windows)]
mod platform {
    use super::VolumeState;
    use std::cell::RefCell;
    use std::time::{Duration, Instant};
    use windows::Win32::Foundation::{CO_E_NOTINITIALIZED, S_FALSE, S_OK};
    use windows::Win32::Media::Audio::Endpoints::IAudioEndpointVolume;
    use windows::Win32::Media::Audio::{eConsole, eRender, IMMDeviceEnumerator, MMDeviceEnumerator};
    use windows::Win32::System::Com::{
        CoCreateInstance, CoInitializeEx, CLSCTX_ALL, COINIT_MULTITHREADED,
    };

    const ENDPOINT_CACHE_TTL: Duration = Duration::from_secs(10);

    struct CachedAudio {
        enumerator: Option<IMMDeviceEnumerator>,
        endpoint: Option<(Instant, IAudioEndpointVolume)>,
    }

    thread_local! {
        static CACHED_AUDIO: RefCell<CachedAudio> = const {
            RefCell::new(CachedAudio {
                enumerator: None,
                endpoint: None,
            })
        };
    }

    unsafe fn create_enumerator() -> Result<IMMDeviceEnumerator, String> {
        match CoCreateInstance::<_, IMMDeviceEnumerator>(&MMDeviceEnumerator, None, CLSCTX_ALL) {
            Ok(e) => Ok(e),
            Err(err) if err.code() == CO_E_NOTINITIALIZED => {
                // Only initialize COM if this thread has not initialized any apartment yet.
                let hr = CoInitializeEx(None, COINIT_MULTITHREADED);
                if hr != S_OK && hr != S_FALSE {
                    return Err(format!("CoInitializeEx failed: {hr:?}"));
                }
                CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)
                    .map_err(|e| format!("MMDeviceEnumerator failed: {e}"))
            }
            Err(e) => Err(format!("MMDeviceEnumerator failed: {e}")),
        }
    }

    unsafe fn activate_endpoint(
        enumerator: &IMMDeviceEnumerator,
    ) -> Result<IAudioEndpointVolume, String> {
        let device = enumerator
            .GetDefaultAudioEndpoint(eRender, eConsole)
            .map_err(|e| format!("Default audio endpoint unavailable: {e}"))?;
        device
            .Activate(CLSCTX_ALL, None)
            .map_err(|e| format!("IAudioEndpointVolume unavailable: {e}"))
    }

    unsafe fn with_endpoint<T>(
        f: impl Fn(&IAudioEndpointVolume) -> windows::core::Result<T>,
    ) -> Result<T, String> {
        CACHED_AUDIO.with(|cell| {
            let mut cache = cell.borrow_mut();

            // Reuse cached endpoint for up to 10s so 1.2s polling does zero COM churn,
            // while still picking up default audio device switches promptly.
            if let Some((at, ref ep)) = cache.endpoint {
                if at.elapsed() < ENDPOINT_CACHE_TTL {
                    if let Ok(res) = f(ep) {
                        return Ok(res);
                    }
                    // Endpoint invalidated (e.g. device unplugged): fall through to refresh.
                }
                cache.endpoint = None;
            }

            if cache.enumerator.is_none() {
                cache.enumerator = Some(create_enumerator()?);
            }
            let ep = match activate_endpoint(cache.enumerator.as_ref().unwrap()) {
                Ok(ep) => ep,
                Err(_) => {
                    // Retry once with a fresh enumerator in case the audio service restarted.
                    cache.enumerator = Some(create_enumerator()?);
                    activate_endpoint(cache.enumerator.as_ref().unwrap())?
                }
            };
            let res = f(&ep).map_err(|e| format!("Volume operation failed: {e}"))?;
            cache.endpoint = Some((Instant::now(), ep));
            Ok(res)
        })
    }

    pub fn get() -> Option<VolumeState> {
        unsafe {
            with_endpoint(|ep| {
                let scalar = ep.GetMasterVolumeLevelScalar()?;
                let muted = ep.GetMute()?.as_bool();
                let level = (scalar.clamp(0.0, 1.0) * 100.0).round() as u8;
                Ok(VolumeState { level, muted })
            })
            .ok()
        }
    }

    pub fn set(level: u8) -> Result<VolumeState, String> {
        let clamped = level.min(100);
        let scalar = clamped as f32 / 100.0;
        unsafe {
            with_endpoint(|ep| {
                ep.SetMasterVolumeLevelScalar(scalar, std::ptr::null())?;
                if clamped > 0 && ep.GetMute().map(|m| m.as_bool()).unwrap_or(false) {
                    let _ = ep.SetMute(false, std::ptr::null());
                }
                let actual = ep
                    .GetMasterVolumeLevelScalar()
                    .map(|v| (v.clamp(0.0, 1.0) * 100.0).round() as u8)
                    .unwrap_or(clamped);
                let muted = ep.GetMute().map(|m| m.as_bool()).unwrap_or(false);
                Ok(VolumeState {
                    level: actual,
                    muted,
                })
            })
        }
    }

    pub fn toggle_mute() -> Result<VolumeState, String> {
        unsafe {
            with_endpoint(|ep| {
                let was_muted = ep.GetMute()?.as_bool();
                let next_muted = !was_muted;
                ep.SetMute(next_muted, std::ptr::null())?;
                let level = ep
                    .GetMasterVolumeLevelScalar()
                    .map(|v| (v.clamp(0.0, 1.0) * 100.0).round() as u8)
                    .unwrap_or(0);
                Ok(VolumeState {
                    level,
                    muted: next_muted,
                })
            })
        }
    }

    pub fn clear_cache() {
        CACHED_AUDIO.with(|cell| {
            if let Ok(mut cache) = cell.try_borrow_mut() {
                cache.endpoint = None;
                cache.enumerator = None;
            }
        });
    }
}

#[cfg(target_os = "macos")]
mod platform {
    use super::VolumeState;

    pub fn clear_cache() {}

    extern "C" {
        fn pal_volume_get() -> i32;
        fn pal_volume_set(level: i32) -> i32;
        fn pal_volume_toggle_mute() -> i32;
    }

    fn decode(raw: i32) -> Option<VolumeState> {
        if raw < 0 {
            return None;
        }
        let level = (raw & 0xFF).min(100) as u8;
        let muted = (raw & 0x100) != 0;
        Some(VolumeState { level, muted })
    }

    pub fn get() -> Option<VolumeState> {
        if cfg!(test) {
            return None;
        }
        decode(unsafe { pal_volume_get() })
    }

    pub fn set(level: u8) -> Result<VolumeState, String> {
        let clamped = level.min(100);
        if cfg!(test) {
            return Ok(VolumeState {
                level: clamped,
                muted: false,
            });
        }
        decode(unsafe { pal_volume_set(clamped as i32) })
            .ok_or_else(|| "System audio volume unavailable".to_string())
    }

    pub fn toggle_mute() -> Result<VolumeState, String> {
        if cfg!(test) {
            return Ok(VolumeState {
                level: 50,
                muted: true,
            });
        }
        decode(unsafe { pal_volume_toggle_mute() })
            .ok_or_else(|| "System audio mute unavailable".to_string())
    }
}

pub fn get_system_volume() -> Option<VolumeState> {
    platform::get()
}

pub fn set_system_volume(level: u8) -> Result<VolumeState, String> {
    platform::set(level)
}

pub fn toggle_system_mute() -> Result<VolumeState, String> {
    platform::toggle_mute()
}

/// Drops any thread-local cached COM audio interfaces before `OleUninitialize()` on shutdown.
pub fn clear_cache() {
    platform::clear_cache();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn volume_query_does_not_panic() {
        if let Some(v) = get_system_volume() {
            assert!(v.level <= 100);
        }
        clear_cache();
    }
}
