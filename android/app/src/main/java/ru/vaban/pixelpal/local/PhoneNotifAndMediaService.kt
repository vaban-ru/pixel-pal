package ru.vaban.pixelpal.local

import android.app.Notification
import android.app.PendingIntent
import android.content.ComponentName
import android.content.Context
import android.content.Intent
import android.media.AudioManager
import android.media.MediaMetadata
import android.media.session.MediaController
import android.media.session.MediaSessionManager
import android.media.session.PlaybackState
import android.provider.Settings
import android.service.notification.NotificationListenerService
import android.service.notification.StatusBarNotification
import kotlinx.coroutines.flow.MutableSharedFlow
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.SharedFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asSharedFlow
import kotlinx.coroutines.flow.asStateFlow
import java.text.SimpleDateFormat
import java.util.Date
import java.util.Locale

data class PhoneNotificationEvent(
    val key: String,
    val packageName: String,
    val appName: String,
    val title: String,
    val body: String,
    val timeStr: String,
    val contentIntent: PendingIntent?,
)

data class PhoneMediaState(
    val hasSession: Boolean = false,
    val playing: Boolean = false,
    val title: String = "",
    val artist: String = "",
)

object PhoneBridge {
    private val _notifications = MutableSharedFlow<PhoneNotificationEvent>(extraBufferCapacity = 32)
    val notifications: SharedFlow<PhoneNotificationEvent> = _notifications.asSharedFlow()

    private val _media = MutableStateFlow(PhoneMediaState())
    val media: StateFlow<PhoneMediaState> = _media.asStateFlow()

    @Volatile
    private var serviceInstance: PixelPalNotificationService? = null

    fun attachService(svc: PixelPalNotificationService?) {
        serviceInstance = svc
        svc?.refreshMedia()
    }

    fun emitNotification(ev: PhoneNotificationEvent) {
        _notifications.tryEmit(ev)
    }

    fun updateMedia(state: PhoneMediaState) {
        _media.value = state
    }

    fun pollMediaFallback(context: Context) {
        val svc = serviceInstance
        if (svc != null) {
            svc.refreshMedia()
            return
        }
        // Fallback if notification listener permission is not granted yet: detect audio active
        val am = context.getSystemService(Context.AUDIO_SERVICE) as? AudioManager
        val active = am?.isMusicActive == true
        val prev = _media.value
        if (prev.hasSession != active || prev.playing != active) {
            _media.value = if (active) {
                PhoneMediaState(hasSession = true, playing = true, title = "", artist = "")
            } else {
                PhoneMediaState()
            }
        }
    }

    fun sendMediaCommand(context: Context, cmd: String) {
        val svc = serviceInstance
        if (svc != null && svc.controlActiveMedia(cmd)) {
            return
        }
        // Fallback via AudioManager media key events
        val am = context.getSystemService(Context.AUDIO_SERVICE) as? AudioManager ?: return
        val keyCode = when (cmd) {
            "prev" -> android.view.KeyEvent.KEYCODE_MEDIA_PREVIOUS
            "next" -> android.view.KeyEvent.KEYCODE_MEDIA_NEXT
            else -> android.view.KeyEvent.KEYCODE_MEDIA_PLAY_PAUSE
        }
        am.dispatchMediaKeyEvent(android.view.KeyEvent(android.view.KeyEvent.ACTION_DOWN, keyCode))
        am.dispatchMediaKeyEvent(android.view.KeyEvent(android.view.KeyEvent.ACTION_UP, keyCode))
    }

    fun isNotificationAccessEnabled(context: Context): Boolean {
        val flat = Settings.Secure.getString(context.contentResolver, "enabled_notification_listeners") ?: return false
        return flat.contains(context.packageName)
    }

    fun openNotificationAccessSettings(context: Context) {
        try {
            val intent = Intent(Settings.ACTION_NOTIFICATION_LISTENER_SETTINGS).apply {
                addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
            }
            context.startActivity(intent)
        } catch (_: Throwable) {
        }
    }
}

class PixelPalNotificationService : NotificationListenerService() {
    private val lastDedup = HashMap<String, Long>()

    override fun onListenerConnected() {
        super.onListenerConnected()
        PhoneBridge.attachService(this)
    }

    override fun onListenerDisconnected() {
        PhoneBridge.attachService(null)
        super.onListenerDisconnected()
    }

    override fun onDestroy() {
        PhoneBridge.attachService(null)
        super.onDestroy()
    }

    override fun onNotificationPosted(sbn: StatusBarNotification?) {
        if (sbn == null) return
        val pkg = sbn.packageName ?: return
        if (pkg == packageName || pkg == "android" || pkg == "com.android.systemui") {
            refreshMedia()
            return
        }
        val notif = sbn.notification ?: return

        // Skip group summaries & silent ongoing system notifications
        val flags = notif.flags
        if ((flags and Notification.FLAG_GROUP_SUMMARY) != 0) return
        if ((flags and Notification.FLAG_ONGOING_EVENT) != 0) {
            refreshMedia()
            return
        }

        val extras = notif.extras
        val title = extras?.getCharSequence(Notification.EXTRA_TITLE)?.toString()?.trim().orEmpty()
        val text = (
            extras?.getCharSequence(Notification.EXTRA_BIG_TEXT)
                ?: extras?.getCharSequence(Notification.EXTRA_TEXT)
            )?.toString()?.trim().orEmpty()

        if (title.isEmpty() && text.isEmpty()) return

        // Deduplicate rapid repeats within 2.5s
        val sig = "$pkg|$title|$text"
        val now = System.currentTimeMillis()
        val prev = lastDedup[sig]
        if (prev != null && now - prev < 2500L) return
        lastDedup[sig] = now
        if (lastDedup.size > 60) {
            val cutoff = now - 15_000L
            lastDedup.entries.removeAll { it.value < cutoff }
        }

        val appName = resolveAppLabel(pkg)
        val timeStr = SimpleDateFormat("HH:mm", Locale.getDefault()).format(Date(now))
        PhoneBridge.emitNotification(
            PhoneNotificationEvent(
                key = sbn.key ?: "$pkg-$now",
                packageName = pkg,
                appName = appName,
                title = title,
                body = text,
                timeStr = timeStr,
                contentIntent = notif.contentIntent,
            )
        )
        refreshMedia()
    }

    override fun onNotificationRemoved(sbn: StatusBarNotification?) {
        refreshMedia()
    }

    fun refreshMedia() {
        try {
            val msm = getSystemService(Context.MEDIA_SESSION_SERVICE) as? MediaSessionManager ?: return
            val comp = ComponentName(this, PixelPalNotificationService::class.java)
            val controllers = msm.getActiveSessions(comp)
            val chosen = pickController(controllers)
            if (chosen == null) {
                PhoneBridge.updateMedia(PhoneMediaState())
                return
            }
            val meta = chosen.metadata
            val pb = chosen.playbackState
            val playing = pb?.state == PlaybackState.STATE_PLAYING
            val title = meta?.getString(MediaMetadata.METADATA_KEY_TITLE)
                ?: meta?.getString(MediaMetadata.METADATA_KEY_DISPLAY_TITLE)
                ?: ""
            val artist = meta?.getString(MediaMetadata.METADATA_KEY_ARTIST)
                ?: meta?.getString(MediaMetadata.METADATA_KEY_ALBUM_ARTIST)
                ?: ""
            PhoneBridge.updateMedia(
                PhoneMediaState(
                    hasSession = true,
                    playing = playing,
                    title = title,
                    artist = artist,
                )
            )
        } catch (_: Throwable) {
        }
    }

    fun controlActiveMedia(cmd: String): Boolean {
        return try {
            val msm = getSystemService(Context.MEDIA_SESSION_SERVICE) as? MediaSessionManager ?: return false
            val comp = ComponentName(this, PixelPalNotificationService::class.java)
            val ctrl = pickController(msm.getActiveSessions(comp)) ?: return false
            when (cmd) {
                "prev" -> ctrl.transportControls.skipToPrevious()
                "next" -> ctrl.transportControls.skipToNext()
                else -> {
                    val isPlaying = ctrl.playbackState?.state == PlaybackState.STATE_PLAYING
                    if (isPlaying) ctrl.transportControls.pause() else ctrl.transportControls.play()
                }
            }
            refreshMedia()
            true
        } catch (_: Throwable) {
            false
        }
    }

    private fun pickController(list: List<MediaController>): MediaController? {
        if (list.isEmpty()) return null
        return list.firstOrNull { it.playbackState?.state == PlaybackState.STATE_PLAYING }
            ?: list.firstOrNull { it.playbackState?.state == PlaybackState.STATE_PAUSED }
            ?: list.firstOrNull()
    }

    private fun resolveAppLabel(pkg: String): String {
        return try {
            val ai = packageManager.getApplicationInfo(pkg, 0)
            packageManager.getApplicationLabel(ai)?.toString()?.ifBlank { pkg } ?: pkg
        } catch (_: Throwable) {
            pkg.substringAfterLast('.')
        }
    }
}
