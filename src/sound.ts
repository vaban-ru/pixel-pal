let audioCtx: AudioContext | null = null;
let closeTimer: number | null = null;

function scheduleIdleClose() {
  if (closeTimer !== null) window.clearTimeout(closeTimer);
  closeTimer = window.setTimeout(() => {
    closeTimer = null;
    if (audioCtx) {
      const ctx = audioCtx;
      audioCtx = null;
      void ctx.close().catch(() => {});
    }
  }, 5000);
}

function getCtx(): AudioContext | null {
  try {
    if (!audioCtx || audioCtx.state === "closed") {
      audioCtx = new AudioContext();
    }
    if (audioCtx.state === "suspended") {
      void audioCtx.resume();
    }
    scheduleIdleClose();
    return audioCtx;
  } catch {
    return null;
  }
}

function playTone(
  freq: number,
  startOffset: number,
  duration: number,
  type: OscillatorType,
  gainPeak: number
) {
  const ctx = getCtx();
  if (!ctx) return;
  const now = ctx.currentTime + startOffset;
  const osc = ctx.createOscillator();
  const gain = ctx.createGain();
  osc.type = type;
  osc.frequency.setValueAtTime(freq, now);
  gain.gain.setValueAtTime(0.0001, now);
  gain.gain.exponentialRampToValueAtTime(gainPeak, now + 0.02);
  gain.gain.exponentialRampToValueAtTime(0.0001, now + duration);
  osc.connect(gain);
  gain.connect(ctx.destination);
  osc.start(now);
  osc.stop(now + duration + 0.02);
}

export function playBreakChime(escalated = false) {
  if (!escalated) {
    // Gentle two-note warm chime
    playTone(523.25, 0.0, 0.25, "sine", 0.12);
    playTone(659.25, 0.14, 0.35, "sine", 0.12);
  } else {
    // More insistent playful alert
    playTone(587.33, 0.0, 0.16, "triangle", 0.14);
    playTone(783.99, 0.16, 0.16, "triangle", 0.14);
    playTone(587.33, 0.34, 0.22, "triangle", 0.14);
  }
}

export function playNotificationPop() {
  playTone(740, 0.0, 0.11, "sine", 0.07);
  playTone(987.77, 0.07, 0.14, "sine", 0.07);
}

export function playPetChirp() {
  playTone(660, 0.0, 0.08, "sine", 0.06);
  playTone(880, 0.06, 0.12, "sine", 0.06);
}
