package ru.vaban.pixelpal.local

import android.app.ActivityManager
import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.content.IntentFilter
import android.hardware.Sensor
import android.hardware.SensorEvent
import android.hardware.SensorEventListener
import android.hardware.SensorManager
import android.net.ConnectivityManager
import android.net.NetworkCapabilities
import android.net.TrafficStats
import android.os.BatteryManager
import android.os.Environment
import android.os.StatFs
import android.os.SystemClock
import ru.vaban.pixelpal.model.HudRow
import kotlin.math.roundToInt
import kotlin.math.sqrt

sealed class PhoneEvent {
    data class PowerChanged(val charging: Boolean, val pct: Int) : PhoneEvent()
    data class BatteryLow(val pct: Int, val critical: Boolean) : PhoneEvent()
    object BatteryFull : PhoneEvent()
    data class WifiChanged(val connected: Boolean) : PhoneEvent()
    object PhysicalShake : PhoneEvent()
}

class PhoneTelemetry(
    private val context: Context,
    private val onEvent: (PhoneEvent) -> Unit,
) : SensorEventListener {
    private var receiverRegistered = false
    private var sensorRegistered = false

    private var lastCharging: Boolean? = null
    private var lastLowNotified: Int = 100
    private var lastFullNotified: Boolean = false
    private var lastWifiConnected: Boolean? = null

    private var prevRxBytes: Long = -1L
    private var prevTxBytes: Long = -1L
    private var prevNetMs: Long = 0L

    // Physical accelerometer shake detection
    private var lastShakeSpikeMs = 0L
    private var shakeCount = 0
    private var lastShakeEventMs = 0L

    private val receiver = object : BroadcastReceiver() {
        override fun onReceive(ctx: Context?, intent: Intent?) {
            when (intent?.action) {
                Intent.ACTION_POWER_CONNECTED,
                Intent.ACTION_POWER_DISCONNECTED,
                Intent.ACTION_BATTERY_CHANGED,
                -> checkBattery(intent)
            }
        }
    }

    fun start() {
        if (!receiverRegistered) {
            try {
                val filter = IntentFilter().apply {
                    addAction(Intent.ACTION_BATTERY_CHANGED)
                    addAction(Intent.ACTION_POWER_CONNECTED)
                    addAction(Intent.ACTION_POWER_DISCONNECTED)
                }
                context.registerReceiver(receiver, filter)
                receiverRegistered = true
            } catch (_: Throwable) {
            }
        }
        if (!sensorRegistered) {
            try {
                val sm = context.getSystemService(Context.SENSOR_SERVICE) as? SensorManager
                val accel = sm?.getDefaultSensor(Sensor.TYPE_ACCELEROMETER)
                if (accel != null) {
                    sm.registerListener(this, accel, SensorManager.SENSOR_DELAY_UI)
                    sensorRegistered = true
                }
            } catch (_: Throwable) {
            }
        }
    }

    fun stop() {
        if (receiverRegistered) {
            try {
                context.unregisterReceiver(receiver)
            } catch (_: Throwable) {
            }
            receiverRegistered = false
        }
        if (sensorRegistered) {
            try {
                val sm = context.getSystemService(Context.SENSOR_SERVICE) as? SensorManager
                sm?.unregisterListener(this)
            } catch (_: Throwable) {
            }
            sensorRegistered = false
        }
    }

    private fun checkBattery(intent: Intent) {
        val level = intent.getIntExtra(BatteryManager.EXTRA_LEVEL, -1)
        val scale = intent.getIntExtra(BatteryManager.EXTRA_SCALE, 100).coerceAtLeast(1)
        val pct = if (level >= 0) (level * 100) / scale else return
        val status = intent.getIntExtra(BatteryManager.EXTRA_STATUS, -1)
        val charging = status == BatteryManager.BATTERY_STATUS_CHARGING ||
            status == BatteryManager.BATTERY_STATUS_FULL

        val prevCh = lastCharging
        lastCharging = charging
        if (prevCh != null && prevCh != charging) {
            onEvent(PhoneEvent.PowerChanged(charging, pct))
            if (charging) lastLowNotified = 100
        }

        if (charging && pct >= 100) {
            if (!lastFullNotified) {
                lastFullNotified = true
                onEvent(PhoneEvent.BatteryFull)
            }
        } else if (pct < 98) {
            lastFullNotified = false
        }

        if (!charging) {
            if (pct <= 10 && lastLowNotified > 10) {
                lastLowNotified = 10
                onEvent(PhoneEvent.BatteryLow(pct, critical = true))
            } else if (pct <= 20 && lastLowNotified > 20) {
                lastLowNotified = 20
                onEvent(PhoneEvent.BatteryLow(pct, critical = false))
            }
        }
    }

    fun sampleHudRows(lang: String): List<HudRow> {
        val rows = ArrayList<HudRow>(5)

        // 1. RAM
        try {
            val am = context.getSystemService(Context.ACTIVITY_SERVICE) as? ActivityManager
            if (am != null) {
                val mi = ActivityManager.MemoryInfo()
                am.getMemoryInfo(mi)
                val totalGb = mi.totalMem.toFloat() / (1024f * 1024f * 1024f)
                val usedGb = ((mi.totalMem - mi.availMem).coerceAtLeast(0L)).toFloat() / (1024f * 1024f * 1024f)
                val pct = if (mi.totalMem > 0) (usedGb / totalGb) * 100f else 0f
                rows.add(
                    HudRow(
                        label = "RAM",
                        pct = pct,
                        value = "${fmtGb(usedGb)}/${totalGb.roundToInt()}G",
                        level = loadLevel(pct),
                        isBar = true,
                    )
                )
            }
        } catch (_: Throwable) {
        }

        // 2. Battery + Temperature
        try {
            val bIntent = context.registerReceiver(null, IntentFilter(Intent.ACTION_BATTERY_CHANGED))
            if (bIntent != null) {
                val lvl = bIntent.getIntExtra(BatteryManager.EXTRA_LEVEL, -1)
                val sc = bIntent.getIntExtra(BatteryManager.EXTRA_SCALE, 100).coerceAtLeast(1)
                val pct = if (lvl >= 0) (lvl * 100) / sc else 0
                val st = bIntent.getIntExtra(BatteryManager.EXTRA_STATUS, -1)
                val charging = st == BatteryManager.BATTERY_STATUS_CHARGING || st == BatteryManager.BATTERY_STATUS_FULL
                val tempTenths = bIntent.getIntExtra(BatteryManager.EXTRA_TEMPERATURE, 0)
                val tempStr = if (tempTenths > 0) " ${tempTenths / 10}°" else ""
                val bolt = if (charging) "⚡" else ""
                val bLevel = when {
                    pct <= 15 && !charging -> "crit"
                    pct <= 30 && !charging -> "warn"
                    else -> "good"
                }
                rows.add(
                    HudRow(
                        label = "BAT",
                        pct = pct.toFloat(),
                        value = "$pct%$bolt$tempStr",
                        level = bLevel,
                        isBar = true,
                    )
                )
            }
        } catch (_: Throwable) {
        }

        // 3. Internal Storage
        try {
            val sf = StatFs(Environment.getDataDirectory().path)
            val total = sf.totalBytes.toFloat()
            val avail = sf.availableBytes.toFloat()
            if (total > 0f) {
                val usedPct = ((total - avail) / total) * 100f
                val freeGb = avail / (1024f * 1024f * 1024f)
                rows.add(
                    HudRow(
                        label = "DSK",
                        pct = usedPct,
                        value = "${usedPct.roundToInt()}% · ${fmtGb(freeGb)}G",
                        level = loadLevel(usedPct),
                        isBar = true,
                    )
                )
            }
        } catch (_: Throwable) {
        }

        // 4. Network traffic speed + Wi-Fi change check
        try {
            val cm = context.getSystemService(Context.CONNECTIVITY_SERVICE) as? ConnectivityManager
            val net = cm?.activeNetwork
            val caps = if (net != null) cm.getNetworkCapabilities(net) else null
            val wifiOn = caps?.hasTransport(NetworkCapabilities.TRANSPORT_WIFI) == true
            val prevW = lastWifiConnected
            lastWifiConnected = wifiOn
            if (prevW != null && prevW != wifiOn) {
                onEvent(PhoneEvent.WifiChanged(wifiOn))
            }

            val rx = TrafficStats.getTotalRxBytes()
            val tx = TrafficStats.getTotalTxBytes()
            val now = SystemClock.elapsedRealtime()
            var downKbs = 0f
            var upKbs = 0f
            if (prevRxBytes >= 0 && rx >= prevRxBytes && tx >= prevTxBytes && now > prevNetMs) {
                val dt = (now - prevNetMs).toFloat() / 1000f
                downKbs = (rx - prevRxBytes).toFloat() / 1024f / dt
                upKbs = (tx - prevTxBytes).toFloat() / 1024f / dt
            }
            prevRxBytes = rx
            prevTxBytes = tx
            prevNetMs = now
            rows.add(
                HudRow(
                    label = "NET",
                    pct = null,
                    value = "↓${fmtSpeed(downKbs)} ↑${fmtSpeed(upKbs)}",
                    level = "ok",
                    isBar = false,
                )
            )
        } catch (_: Throwable) {
        }

        // 5. Phone uptime
        val upSec = SystemClock.elapsedRealtime() / 1000L
        rows.add(
            HudRow(
                label = "UP",
                pct = null,
                value = fmtUptime(upSec, lang),
                level = "ok",
                isBar = false,
            )
        )

        return rows
    }

    override fun onSensorChanged(event: SensorEvent?) {
        if (event == null || event.sensor.type != Sensor.TYPE_ACCELEROMETER) return
        val gx = event.values[0] / SensorManager.GRAVITY_EARTH
        val gy = event.values[1] / SensorManager.GRAVITY_EARTH
        val gz = event.values[2] / SensorManager.GRAVITY_EARTH
        val gForce = sqrt((gx * gx + gy * gy + gz * gz).toDouble())
        if (gForce > 2.35) {
            val now = System.currentTimeMillis()
            if (now - lastShakeSpikeMs < 650L) {
                shakeCount++
            } else {
                shakeCount = 1
            }
            lastShakeSpikeMs = now
            if (shakeCount >= 2 && now - lastShakeEventMs > 3000L) {
                shakeCount = 0
                lastShakeEventMs = now
                onEvent(PhoneEvent.PhysicalShake)
            }
        }
    }

    override fun onAccuracyChanged(sensor: Sensor?, accuracy: Int) {}

    private fun loadLevel(pct: Float): String = when {
        pct >= 90f -> "crit"
        pct >= 75f -> "warn"
        else -> "ok"
    }

    private fun fmtGb(gb: Float): String =
        if (gb >= 100f) gb.roundToInt().toString() else String.format(java.util.Locale.US, "%.1f", gb)

    private fun fmtSpeed(kbs: Float): String = when {
        kbs >= 1024f * 100f -> "${(kbs / 1024f).roundToInt()}M"
        kbs >= 1024f -> String.format(java.util.Locale.US, "%.1fM", kbs / 1024f)
        kbs >= 1f -> "${kbs.roundToInt()}K"
        else -> "0K"
    }

    private fun fmtUptime(sec: Long, lang: String): String {
        val m = sec / 60
        val d = m / (60 * 24)
        val h = (m % (60 * 24)) / 60
        val mm = m % 60
        return if (lang == "en") {
            when {
                d > 0 -> "${d}d ${h}h"
                h > 0 -> "${h}h ${mm}m"
                else -> "${mm}m"
            }
        } else {
            when {
                d > 0 -> "${d}д ${h}ч"
                h > 0 -> "${h}ч ${mm}м"
                else -> "${mm}м"
            }
        }
    }
}
