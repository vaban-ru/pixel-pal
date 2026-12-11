package ru.vaban.pixelpal.audio

import android.media.AudioAttributes
import android.media.AudioFormat
import android.media.AudioManager
import android.media.AudioTrack
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.launch
import kotlin.math.PI
import kotlin.math.abs
import kotlin.math.ceil
import kotlin.math.max
import kotlin.math.pow
import kotlin.math.sin

/**
 * Exact 8-bit PCM chime synthesizer matching Pixel Pal's Rust `src/sound.rs`.
 * Zero external audio files and zero background audio threads when idle.
 */
object ChipSoundSynth {
    private const val SAMPLE_RATE = 22050
    private val scope = CoroutineScope(SupervisorJob() + Dispatchers.IO)

    private enum class Wave { SINE, TRIANGLE }

    private data class Tone(
        val freq: Float,
        val startSec: Float,
        val durSec: Float,
        val wave: Wave,
        val gain: Float,
    )

    private val cache = HashMap<String, ShortArray>()

    fun play(kind: String) {
        scope.launch {
            try {
                val pcm = synchronized(cache) {
                    cache.getOrPut(kind) { synthesizeForKind(kind) }
                }
                playPcm(pcm)
            } catch (_: Throwable) {
            }
        }
    }

    private fun synthesizeForKind(kind: String): ShortArray {
        val tones = when (kind) {
            "notify" -> listOf(
                Tone(740.0f, 0.0f, 0.11f, Wave.SINE, 0.22f),
                Tone(987.77f, 0.07f, 0.14f, Wave.SINE, 0.22f),
            )
            "break_soft" -> listOf(
                Tone(523.25f, 0.0f, 0.25f, Wave.SINE, 0.32f),
                Tone(659.25f, 0.14f, 0.35f, Wave.SINE, 0.32f),
            )
            "break_escalated" -> listOf(
                Tone(587.33f, 0.0f, 0.16f, Wave.TRIANGLE, 0.34f),
                Tone(783.99f, 0.16f, 0.16f, Wave.TRIANGLE, 0.34f),
                Tone(587.33f, 0.34f, 0.22f, Wave.TRIANGLE, 0.34f),
            )
            else -> listOf( // "click"
                Tone(660.0f, 0.0f, 0.08f, Wave.SINE, 0.20f),
                Tone(880.0f, 0.06f, 0.12f, Wave.SINE, 0.20f),
            )
        }
        return renderTones(tones)
    }

    private fun renderTones(tones: List<Tone>): ShortArray {
        var totalSec = 0.1f
        for (t in tones) {
            totalSec = max(totalSec, t.startSec + t.durSec + 0.03f)
        }
        val numSamples = ceil(totalSec * SAMPLE_RATE).toInt()
        val mix = FloatArray(numSamples)

        for (t in tones) {
            val startI = (t.startSec * SAMPLE_RATE).toInt()
            val lenI = ((t.durSec + 0.02f) * SAMPLE_RATE).toInt()
            val attackI = max(1f, 0.015f * SAMPLE_RATE)
            for (k in 0 until lenI) {
                val idx = startI + k
                if (idx >= numSamples) break
                val localT = k.toFloat() / SAMPLE_RATE
                val env = if (k < attackI) {
                    k / attackI
                } else {
                    val decayT = max(0f, localT - 0.015f) / max(0.01f, t.durSec)
                    (1f - decayT).coerceIn(0f, 1f).toDouble().pow(2.2).toFloat()
                }
                val phase = (localT * t.freq) % 1f
                val raw = when (t.wave) {
                    Wave.SINE -> sin(phase * 2.0 * PI).toFloat()
                    Wave.TRIANGLE -> 4f * abs(phase - 0.5f) - 1f
                }
                mix[idx] += raw * env * t.gain
            }
        }

        val out = ShortArray(numSamples)
        for (i in 0 until numSamples) {
            out[i] = (mix[i].coerceIn(-0.98f, 0.98f) * 32767f).toInt().toShort()
        }
        return out
    }

    private fun playPcm(pcm: ShortArray) {
        val byteLen = pcm.size * 2
        val attrs = AudioAttributes.Builder()
            .setUsage(AudioAttributes.USAGE_ASSISTANCE_SONIFICATION)
            .setContentType(AudioAttributes.CONTENT_TYPE_SONIFICATION)
            .build()
        val fmt = AudioFormat.Builder()
            .setSampleRate(SAMPLE_RATE)
            .setEncoding(AudioFormat.ENCODING_PCM_16BIT)
            .setChannelMask(AudioFormat.CHANNEL_OUT_MONO)
            .build()
        val track = AudioTrack(
            attrs,
            fmt,
            byteLen,
            AudioTrack.MODE_STATIC,
            AudioManager.AUDIO_SESSION_ID_GENERATE,
        )
        try {
            track.write(pcm, 0, pcm.size)
            track.play()
            val durMs = (pcm.size * 1000L) / SAMPLE_RATE + 60L
            Thread.sleep(durMs)
        } finally {
            try {
                track.stop()
            } catch (_: Throwable) {
            }
            track.release()
        }
    }
}
