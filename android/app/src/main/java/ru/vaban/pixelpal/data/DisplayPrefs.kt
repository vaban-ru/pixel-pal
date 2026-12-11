package ru.vaban.pixelpal.data

import android.content.Context
import android.graphics.Bitmap
import android.graphics.BitmapFactory
import ru.vaban.pixelpal.model.DisplayBgMode
import ru.vaban.pixelpal.model.LocalDisplaySettings
import ru.vaban.pixelpal.model.OrientationMode
import ru.vaban.pixelpal.model.SavedPc
import ru.vaban.pixelpal.model.SourceMode
import java.io.File
import java.io.FileOutputStream

class DisplayPrefs(private val context: Context) {
    private val prefs = context.getSharedPreferences("pixel_pal_display", Context.MODE_PRIVATE)

    fun loadSavedPc(): SavedPc? {
        val token = prefs.getString("pc_token", null)?.trim().orEmpty()
        val hostsRaw = prefs.getString("pc_hosts", null)?.trim().orEmpty()
        if (token.isEmpty() || hostsRaw.isEmpty()) return null
        val hosts = hostsRaw.split(",").map { it.trim() }.filter { it.isNotEmpty() }
        if (hosts.isEmpty()) return null
        val port = prefs.getInt("pc_port", 47831)
        val pcName = prefs.getString("pc_name", "Windows PC") ?: "Windows PC"
        return SavedPc(hosts = hosts, port = port, token = token, pcName = pcName)
    }

    fun savePc(pc: SavedPc) {
        prefs.edit()
            .putString("pc_hosts", pc.hosts.distinct().joinToString(","))
            .putInt("pc_port", pc.port)
            .putString("pc_token", pc.token)
            .putString("pc_name", pc.pcName)
            .apply()
    }

    fun clearSavedPc() {
        prefs.edit()
            .remove("pc_hosts")
            .remove("pc_port")
            .remove("pc_token")
            .remove("pc_name")
            .apply()
    }

    fun loadDisplaySettings(): LocalDisplaySettings {
        return LocalDisplaySettings(
            bgMode = DisplayBgMode.fromKey(prefs.getString("bg_mode", null)),
            showClock = prefs.getBoolean("show_clock", true),
            showDate = prefs.getBoolean("show_date", true),
            showSysMonitor = prefs.getBoolean("show_sys_monitor", true),
            petScale = prefs.getFloat("pet_scale", 1.0f).coerceIn(0.7f, 1.5f),
            burnInProtection = prefs.getBoolean("burn_in_protection", true),
            nightDimEnabled = prefs.getBoolean("night_dim_enabled", true),
            nightStartHour = prefs.getInt("night_start_hour", 23),
            nightEndHour = prefs.getInt("night_end_hour", 7),
            offlineDimMinutes = prefs.getInt("offline_dim_minutes", 0),
            orientationMode = OrientationMode.fromKey(prefs.getString("orientation_mode", null)),
            sourceMode = SourceMode.fromKey(prefs.getString("source_mode", null)),
            localSkinId = prefs.getString("local_skin_id", "clawd") ?: "clawd",
            localAccessory = prefs.getString("local_accessory", "none") ?: "none",
            localSoundEnabled = prefs.getBoolean("local_sound_enabled", true),
            localSysMonitorEnabled = prefs.getBoolean("local_sys_monitor_enabled", true),
            standaloneActive = prefs.getBoolean("standalone_active", false),
        )
    }

    fun saveDisplaySettings(s: LocalDisplaySettings) {
        prefs.edit()
            .putString("bg_mode", s.bgMode.key)
            .putBoolean("show_clock", s.showClock)
            .putBoolean("show_date", s.showDate)
            .putBoolean("show_sys_monitor", s.showSysMonitor)
            .putFloat("pet_scale", s.petScale)
            .putBoolean("burn_in_protection", s.burnInProtection)
            .putBoolean("night_dim_enabled", s.nightDimEnabled)
            .putInt("night_start_hour", s.nightStartHour)
            .putInt("night_end_hour", s.nightEndHour)
            .putInt("offline_dim_minutes", s.offlineDimMinutes)
            .putString("orientation_mode", s.orientationMode.key)
            .putString("source_mode", s.sourceMode.key)
            .putString("local_skin_id", s.localSkinId)
            .putString("local_accessory", s.localAccessory)
            .putBoolean("local_sound_enabled", s.localSoundEnabled)
            .putBoolean("local_sys_monitor_enabled", s.localSysMonitorEnabled)
            .putBoolean("standalone_active", s.standaloneActive)
            .apply()
    }

    private fun sleepFrameFile(): File = File(context.filesDir, "cached_sleep_frame.png")

    fun saveCachedSleepFrame(bitmap: Bitmap) {
        try {
            FileOutputStream(sleepFrameFile()).use { out ->
                bitmap.compress(Bitmap.CompressFormat.PNG, 100, out)
            }
        } catch (_: Throwable) {
        }
    }

    fun loadCachedSleepFrame(): Bitmap? {
        return try {
            val f = sleepFrameFile()
            if (f.exists()) BitmapFactory.decodeFile(f.absolutePath) else null
        } catch (_: Throwable) {
            null
        }
    }
}
