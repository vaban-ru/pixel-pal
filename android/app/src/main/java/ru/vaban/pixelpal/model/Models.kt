package ru.vaban.pixelpal.model

data class DiscoveredPc(
    val host: String,
    val port: Int,
    val pcName: String,
    val skinName: String,
    val paired: Boolean,
    val lastSeenMs: Long,
)

data class SavedPc(
    val hosts: List<String>,
    val port: Int,
    val token: String,
    val pcName: String,
)

data class QrPairData(
    val hosts: List<String>,
    val port: Int,
    val pin: String,
    val pcName: String,
)

enum class ConnectionStatus {
    DISCONNECTED,
    CONNECTING,
    CONNECTED,
    RECONNECTING,
    AUTH_ERROR,
}

enum class DisplayBgMode(val key: String) {
    AMOLED("amoled"),
    GRAPHITE("graphite"),
    LIGHT("light"),
    FOLLOW_PC("follow_pc");

    companion object {
        fun fromKey(k: String?): DisplayBgMode =
            entries.firstOrNull { it.key == k } ?: AMOLED
    }
}

enum class OrientationMode(val key: String) {
    AUTO("auto"),
    LANDSCAPE("landscape"),
    PORTRAIT("portrait");

    companion object {
        fun fromKey(k: String?): OrientationMode =
            entries.firstOrNull { it.key == k } ?: AUTO
    }
}

enum class SourceMode(val key: String) {
    AUTO("auto"),
    PC_ONLY("pc"),
    PHONE_ONLY("phone");

    companion object {
        fun fromKey(k: String?): SourceMode =
            entries.firstOrNull { it.key == k } ?: AUTO
    }
}

data class LocalDisplaySettings(
    val bgMode: DisplayBgMode = DisplayBgMode.AMOLED,
    val showClock: Boolean = true,
    val showDate: Boolean = true,
    val showSysMonitor: Boolean = true,
    val petScale: Float = 1.0f,
    val burnInProtection: Boolean = true,
    val nightDimEnabled: Boolean = true,
    val nightStartHour: Int = 23,
    val nightEndHour: Int = 7,
    val offlineDimMinutes: Int = 0, // 0 = never turn off screen; >0 = release keep-screen-on after N min offline
    val orientationMode: OrientationMode = OrientationMode.AUTO,
    val sourceMode: SourceMode = SourceMode.AUTO,
    val localSkinId: String = "clawd",
    val localAccessory: String = "none",
    val localSoundEnabled: Boolean = true,
    val localSysMonitorEnabled: Boolean = true,
    val standaloneActive: Boolean = false,
)

data class RemoteActivity(
    val kind: String = "idle",
    val appName: String = "",
    val isTyping: Boolean = false,
    val isMusic: Boolean = false,
    val isWatching: Boolean = false,
    val isInCall: Boolean = false,
    val hasMediaSession: Boolean = false,
    val mediaPlaying: Boolean = false,
    val mediaTitle: String = "",
    val mediaArtist: String = "",
)

data class BubbleAction(
    val id: String,
    val label: String,
    val primary: Boolean,
)

data class RemoteBubble(
    val index: Int,
    val badge: String,
    val title: String,
    val text: String,
    val style: String, // "normal" | "escalated" | "achievement" | "bsod"
    val colorSwatch: String?,
    val accentBorder: String?,
    val actions: List<BubbleAction>,
    val copyableText: String?,
    val clickable: Boolean,
    val isBreak: Boolean,
    val copied: Boolean,
)

data class HudRow(
    val label: String,
    val pct: Float?,
    val value: String,
    val level: String, // "ok" | "warn" | "crit" | "good"
    val isBar: Boolean,
)

data class FloatingParticle(
    val sym: String,
    val colorHex: String,
    val xOffset: Float,
    val ageMs: Long,
)

data class RemoteState(
    val lang: String = "ru",
    val pcDarkTheme: Boolean = true,
    val skinId: String = "clawd",
    val skinName: String = "Clawd",
    val skinAccent: String = "#50a8eb",
    val sleeping: Boolean = false,
    val dnd: Boolean = false,
    val awayActive: Boolean = false,
    val soundMode: String = "pc",
    val miniPlayerEnabled: Boolean = true,
    val sysMonitorEnabled: Boolean = false,
    val activity: RemoteActivity = RemoteActivity(),
    val audioBands: List<Int> = listOf(0, 0, 0, 0, 0),
    val bubbles: List<RemoteBubble> = emptyList(),
    val hudRows: List<HudRow> = emptyList(),
    val particles: List<FloatingParticle> = emptyList(),
    val notifCount: Int = 0,
    val clipCount: Int = 0,
)

data class HubNotifItem(
    val index: Int,
    val appName: String,
    val title: String,
    val body: String,
    val timeStr: String,
    val copied: Boolean,
)

data class HubClipItem(
    val index: Int,
    val text: String,
    val timeStr: String,
    val copied: Boolean,
)

data class HubDayHistory(
    val date: String,
    val workSec: Long,
    val workText: String,
    val restSec: Long,
    val restText: String,
    val breaks: Int,
)

data class HubStats(
    val workSec: Long = 0,
    val workText: String = "0 мин",
    val restSec: Long = 0,
    val restText: String = "0 мин",
    val breaks: Int = 0,
    val activeWorkMin: Long = 0,
    val breakIntervalMin: Int = 45,
    val history: List<HubDayHistory> = emptyList(),
)

data class HubTypingRecord(
    val cpm: Int,
    val keys: Int,
    val durationSec: Long,
    val timeStr: String,
)

data class HubTyping(
    val todayAvgCpm: Int = 0,
    val todayBestCpm: Int = 0,
    val todaySessions: Int = 0,
    val top: List<HubTypingRecord> = emptyList(),
)

data class RemoteHub(
    val notifs: List<HubNotifItem> = emptyList(),
    val clips: List<HubClipItem> = emptyList(),
    val stats: HubStats = HubStats(),
    val typing: HubTyping = HubTyping(),
)
