package ru.vaban.pixelpal.net

import android.graphics.Bitmap
import android.os.Build
import androidx.compose.ui.graphics.ImageBitmap
import androidx.compose.ui.graphics.asImageBitmap
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.launch
import okhttp3.OkHttpClient
import okhttp3.Request
import okhttp3.Response
import okhttp3.WebSocket
import okhttp3.WebSocketListener
import okio.ByteString
import org.json.JSONArray
import org.json.JSONObject
import ru.vaban.pixelpal.audio.ChipSoundSynth
import ru.vaban.pixelpal.data.DisplayPrefs
import ru.vaban.pixelpal.model.BubbleAction
import ru.vaban.pixelpal.model.ConnectionStatus
import ru.vaban.pixelpal.model.FloatingParticle
import ru.vaban.pixelpal.model.HubClipItem
import ru.vaban.pixelpal.model.HubDayHistory
import ru.vaban.pixelpal.model.HubNotifItem
import ru.vaban.pixelpal.model.HubStats
import ru.vaban.pixelpal.model.HubTyping
import ru.vaban.pixelpal.model.HubTypingRecord
import ru.vaban.pixelpal.model.HudRow
import ru.vaban.pixelpal.model.RemoteActivity
import ru.vaban.pixelpal.model.RemoteBubble
import ru.vaban.pixelpal.model.RemoteHub
import ru.vaban.pixelpal.model.RemoteState
import ru.vaban.pixelpal.model.SavedPc
import java.io.ByteArrayOutputStream
import java.util.concurrent.TimeUnit
import java.util.concurrent.atomic.AtomicInteger
import java.util.zip.Inflater

class PixelPalClient(private val prefs: DisplayPrefs) {
    private val scope = CoroutineScope(SupervisorJob() + Dispatchers.IO)
    private val httpClient = OkHttpClient.Builder()
        .connectTimeout(2200, TimeUnit.MILLISECONDS)
        .readTimeout(0, TimeUnit.MILLISECONDS)
        .pingInterval(15, TimeUnit.SECONDS)
        .build()

    private val _status = MutableStateFlow(ConnectionStatus.DISCONNECTED)
    val status: StateFlow<ConnectionStatus> = _status.asStateFlow()

    private val _statusMessage = MutableStateFlow<String?>(null)
    val statusMessage: StateFlow<String?> = _statusMessage.asStateFlow()

    private val _pcName = MutableStateFlow(prefs.loadSavedPc()?.pcName ?: "Windows PC")
    val pcName: StateFlow<String> = _pcName.asStateFlow()

    private val _remoteState = MutableStateFlow(RemoteState())
    val remoteState: StateFlow<RemoteState> = _remoteState.asStateFlow()

    private val _remoteHub = MutableStateFlow(RemoteHub())
    val remoteHub: StateFlow<RemoteHub> = _remoteHub.asStateFlow()

    private val _petFrame = MutableStateFlow<ImageBitmap?>(null)
    val petFrame: StateFlow<ImageBitmap?> = _petFrame.asStateFlow()

    private val _cachedSleepFrame = MutableStateFlow<ImageBitmap?>(
        prefs.loadCachedSleepFrame()?.asImageBitmap()
    )
    val cachedSleepFrame: StateFlow<ImageBitmap?> = _cachedSleepFrame.asStateFlow()

    private val _offlineSinceMs = MutableStateFlow<Long?>(null)
    val offlineSinceMs: StateFlow<Long?> = _offlineSinceMs.asStateFlow()

    @Volatile
    private var activeWs: WebSocket? = null
    private var reconnectJob: Job? = null
    private var targetHosts: List<String> = emptyList()
    private var targetPort: Int = 47831
    private var authToken: String? = null
    private var pairingPin: String? = null
    private var shouldAutoReconnect = false
    private var hostIndex = 0
    private var lastSavedSleepAt = 0L
    private val generation = AtomicInteger(0)

    private val deviceLabel: String
        get() {
            val m = Build.MODEL?.trim().orEmpty()
            val b = Build.BRAND?.trim().orEmpty()
            return if (m.isNotEmpty() && m.lowercase().startsWith(b.lowercase())) {
                m
            } else if (m.isNotEmpty() && b.isNotEmpty()) {
                "${b.replaceFirstChar { it.uppercase() }} $m"
            } else {
                m.ifEmpty { "Android" }
            }
        }

    fun connectSaved(): Boolean {
        val saved = prefs.loadSavedPc() ?: return false
        _pcName.value = saved.pcName
        connectWithToken(saved.hosts, saved.port, saved.token, saved.pcName)
        return true
    }

    fun pairWithPin(hosts: List<String>, port: Int, pin: String, pcNameHint: String) {
        val cleanHosts = hosts.map { it.trim() }.filter { it.isNotEmpty() }
        if (cleanHosts.isEmpty()) return
        targetHosts = cleanHosts
        targetPort = port
        authToken = null
        pairingPin = pin.filter { it.isDigit() }
        shouldAutoReconnect = false
        hostIndex = 0
        _pcName.value = pcNameHint
        _statusMessage.value = null
        openSocket(isReconnect = false)
    }

    fun connectWithToken(hosts: List<String>, port: Int, token: String, pcNameHint: String) {
        val cleanHosts = hosts.map { it.trim() }.filter { it.isNotEmpty() }
        if (cleanHosts.isEmpty()) return
        targetHosts = cleanHosts
        targetPort = port
        authToken = token
        pairingPin = null
        shouldAutoReconnect = true
        hostIndex = 0
        _pcName.value = pcNameHint
        _statusMessage.value = null
        openSocket(isReconnect = false)
    }

    fun nudgeReconnectIfMatching(discoveredHost: String, port: Int) {
        if (!shouldAutoReconnect) return
        if (_status.value == ConnectionStatus.CONNECTED || _status.value == ConnectionStatus.CONNECTING) {
            return
        }
        val token = authToken ?: return
        val updated = (listOf(discoveredHost) + targetHosts).distinct()
        targetHosts = updated
        targetPort = port
        hostIndex = 0
        reconnectJob?.cancel()
        openSocket(isReconnect = true)
        prefs.savePc(SavedPc(hosts = updated, port = port, token = token, pcName = _pcName.value))
    }

    fun disconnect(clearSaved: Boolean) {
        shouldAutoReconnect = false
        reconnectJob?.cancel()
        generation.incrementAndGet()
        try {
            activeWs?.close(1000, "user_disconnect")
        } catch (_: Throwable) {
        }
        activeWs = null
        if (clearSaved) {
            prefs.clearSavedPc()
            authToken = null
            pairingPin = null
        }
        _status.value = ConnectionStatus.DISCONNECTED
        _statusMessage.value = null
        _offlineSinceMs.value = null
    }

    private fun openSocket(isReconnect: Boolean) {
        reconnectJob?.cancel()
        val myGen = generation.incrementAndGet()
        try {
            activeWs?.close(1000, "reopen")
        } catch (_: Throwable) {
        }
        activeWs = null

        val host = targetHosts.getOrNull(hostIndex % targetHosts.size) ?: return
        _status.value = if (isReconnect) ConnectionStatus.RECONNECTING else ConnectionStatus.CONNECTING

        val req = Request.Builder()
            .url("ws://$host:$targetPort")
            .build()

        activeWs = httpClient.newWebSocket(req, object : WebSocketListener() {
            override fun onOpen(webSocket: WebSocket, response: Response) {
                if (generation.get() != myGen) {
                    webSocket.close(1000, "stale")
                    return
                }
                val handshake = JSONObject().apply {
                    if (!pairingPin.isNullOrEmpty()) {
                        put("type", "pair")
                        put("pin", pairingPin)
                    } else {
                        put("type", "auth")
                        put("token", authToken.orEmpty())
                    }
                    put("deviceName", deviceLabel)
                }
                webSocket.send(handshake.toString())
            }

            override fun onMessage(webSocket: WebSocket, text: String) {
                if (generation.get() != myGen) return
                handleTextMessage(text, host)
            }

            override fun onMessage(webSocket: WebSocket, bytes: ByteString) {
                if (generation.get() != myGen) return
                handleBinaryFrame(bytes.toByteArray())
            }

            override fun onClosing(webSocket: WebSocket, code: Int, reason: String) {
                if (generation.get() != myGen) return
                webSocket.close(1000, null)
                if (reason == "unpaired") {
                    shouldAutoReconnect = false
                    prefs.clearSavedPc()
                    _status.value = ConnectionStatus.AUTH_ERROR
                    _statusMessage.value = "unpaired"
                } else if (reason == "replaced") {
                    shouldAutoReconnect = false
                    _status.value = ConnectionStatus.DISCONNECTED
                    _statusMessage.value = "replaced"
                } else if (reason == "disabled" || reason == "locked") {
                    shouldAutoReconnect = false
                    _status.value = ConnectionStatus.DISCONNECTED
                    _statusMessage.value = reason
                }
            }

            override fun onClosed(webSocket: WebSocket, code: Int, reason: String) {
                if (generation.get() != myGen) return
                activeWs = null
                if (shouldAutoReconnect) {
                    scheduleReconnect()
                } else if (_status.value != ConnectionStatus.AUTH_ERROR) {
                    _status.value = ConnectionStatus.DISCONNECTED
                }
            }

            override fun onFailure(webSocket: WebSocket, t: Throwable, response: Response?) {
                if (generation.get() != myGen) return
                activeWs = null
                if (!pairingPin.isNullOrEmpty() && hostIndex + 1 < targetHosts.size) {
                    hostIndex++
                    openSocket(isReconnect = false)
                } else if (shouldAutoReconnect) {
                    hostIndex++
                    scheduleReconnect()
                } else {
                    _status.value = ConnectionStatus.DISCONNECTED
                    val detail = t.localizedMessage?.takeIf { it.isNotBlank() }
                        ?: t.javaClass.simpleName
                    _statusMessage.value = detail
                }
            }
        })
    }

    private fun scheduleReconnect() {
        if (_offlineSinceMs.value == null) {
            _offlineSinceMs.value = System.currentTimeMillis()
        }
        _status.value = ConnectionStatus.RECONNECTING
        reconnectJob?.cancel()
        val myGen = generation.get()
        reconnectJob = scope.launch {
            delay(2500L)
            if (shouldAutoReconnect && generation.get() == myGen) {
                openSocket(isReconnect = true)
            }
        }
    }

    private fun handleTextMessage(text: String, connectedHost: String) {
        try {
            val obj = JSONObject(text)
            when (obj.optString("type")) {
                "auth_ok" -> {
                    val tok = obj.optString("token")
                    val pc = obj.optString("pcName", _pcName.value)
                    authToken = tok
                    pairingPin = null
                    shouldAutoReconnect = true
                    _pcName.value = pc
                    _statusMessage.value = null
                    _offlineSinceMs.value = null
                    _status.value = ConnectionStatus.CONNECTED
                    val orderedHosts = (listOf(connectedHost) + targetHosts).distinct()
                    targetHosts = orderedHosts
                    prefs.savePc(SavedPc(orderedHosts, targetPort, tok, pc))
                }
                "auth_err" -> {
                    val reason = obj.optString("reason", "invalid_credentials")
                    shouldAutoReconnect = false
                    if (reason == "disabled" || reason == "locked") {
                        _status.value = ConnectionStatus.DISCONNECTED
                        _statusMessage.value = reason
                    } else {
                        _status.value = ConnectionStatus.AUTH_ERROR
                        _statusMessage.value = reason
                        if (authToken != null && pairingPin == null) {
                            // Saved token was revoked on PC
                            prefs.clearSavedPc()
                        }
                    }
                }
                "state" -> {
                    _remoteState.value = parseState(obj)
                }
                "hub" -> {
                    _remoteHub.value = parseHub(obj)
                }
                "sound" -> {
                    val kind = obj.optString("kind", "click")
                    ChipSoundSynth.play(kind, obj.optInt("volume", 100))
                }
            }
        } catch (_: Throwable) {
        }
    }

    private fun handleBinaryFrame(data: ByteArray) {
        if (data.size < 9 || data[0] != 0x01.toByte()) return
        val flags = data[1].toInt() and 0xFF
        val isSleep = (flags and 0x01) != 0
        val w = (data[2].toInt() and 0xFF) or ((data[3].toInt() and 0xFF) shl 8)
        val h = (data[4].toInt() and 0xFF) or ((data[5].toInt() and 0xFF) shl 8)
        if (w <= 0 || h <= 0 || w > 512 || h > 512) return

        val raw = inflateZlib(data, 8, data.size - 8) ?: return
        val expected = w * h * 4
        if (raw.size < expected) return

        val argb = IntArray(w * h)
        var p = 0
        for (i in argb.indices) {
            val r = raw[p].toInt() and 0xFF
            val g = raw[p + 1].toInt() and 0xFF
            val b = raw[p + 2].toInt() and 0xFF
            val a = raw[p + 3].toInt() and 0xFF
            argb[i] = (a shl 24) or (r shl 16) or (g shl 8) or b
            p += 4
        }

        val bmp = Bitmap.createBitmap(w, h, Bitmap.Config.ARGB_8888)
        bmp.setPixels(argb, 0, w, 0, 0, w, h)
        val img = bmp.asImageBitmap()
        _petFrame.value = img

        // Cache a crisp sleep frame (or first frame if no sleep frame cached yet) for offline display
        val now = System.currentTimeMillis()
        if ((isSleep && now - lastSavedSleepAt > 30_000L) || _cachedSleepFrame.value == null) {
            lastSavedSleepAt = now
            _cachedSleepFrame.value = img
            prefs.saveCachedSleepFrame(bmp)
        }
    }

    private fun inflateZlib(src: ByteArray, offset: Int, len: Int): ByteArray? {
        val inflater = Inflater()
        return try {
            inflater.setInput(src, offset, len)
            val out = ByteArrayOutputStream(180 * 158 * 4)
            val chunk = ByteArray(16384)
            while (!inflater.finished()) {
                val count = inflater.inflate(chunk)
                if (count == 0) {
                    if (inflater.needsInput() || inflater.needsDictionary()) break
                } else {
                    out.write(chunk, 0, count)
                }
            }
            out.toByteArray()
        } catch (_: Throwable) {
            null
        } finally {
            inflater.end()
        }
    }

    // ---- Outgoing commands to PC ----
    private fun sendCmd(block: JSONObject.() -> Unit) {
        val ws = activeWs ?: return
        val obj = JSONObject().apply(block)
        ws.send(obj.toString())
    }

    fun tapPet() = sendCmd { put("type", "pet_tap") }
    fun shakePet() = sendCmd { put("type", "pet_shake") }
    fun closeBubble(index: Int) = sendCmd { put("type", "bubble_close"); put("index", index) }
    fun copyBubble(index: Int) = sendCmd { put("type", "bubble_copy"); put("index", index) }
    fun clickBubbleBody(index: Int) = sendCmd { put("type", "bubble_body_click"); put("index", index) }
    fun triggerBubbleAction(index: Int, actionId: String) = sendCmd {
        put("type", "bubble_action")
        put("index", index)
        put("actionId", actionId)
    }

    fun mediaControl(cmd: String) = sendCmd { put("type", "media"); put("cmd", cmd) }
    fun requestHub() = sendCmd { put("type", "hub_request") }
    fun clearHub(tab: String) = sendCmd { put("type", "hub_clear"); put("tab", tab) }
    fun clickHubNotif(index: Int) = sendCmd { put("type", "hub_notif_click"); put("index", index) }
    fun copyHubNotif(index: Int) = sendCmd { put("type", "hub_notif_copy"); put("index", index) }
    fun copyHubClip(index: Int) = sendCmd { put("type", "hub_clip_copy"); put("index", index) }
    fun toggleDnd() = sendCmd { put("type", "toggle_dnd") }
    fun toggleAway() = sendCmd { put("type", "toggle_away") }
    fun resetBreak() = sendCmd { put("type", "reset_break") }
    fun toggleSysMonitor() = sendCmd { put("type", "toggle_sys_monitor") }
    fun setVolume(level: Int) = sendCmd { put("type", "set_volume"); put("level", level.coerceIn(0, 100)) }
    fun toggleMute() = sendCmd { put("type", "toggle_mute") }

    // ---- JSON Parsers ----
    private fun parseState(o: JSONObject): RemoteState {
        val actObj = o.optJSONObject("activity") ?: JSONObject()
        val act = RemoteActivity(
            kind = actObj.optString("kind", "idle"),
            appName = actObj.optString("appName", ""),
            isTyping = actObj.optBoolean("isTyping", false),
            isMusic = actObj.optBoolean("isMusic", false),
            isWatching = actObj.optBoolean("isWatching", false),
            isInCall = actObj.optBoolean("isInCall", false),
            hasMediaSession = actObj.optBoolean("hasMediaSession", false),
            mediaPlaying = actObj.optBoolean("mediaPlaying", false),
            mediaTitle = actObj.optString("mediaTitle", ""),
            mediaArtist = actObj.optString("mediaArtist", ""),
        )

        val bandsArr = o.optJSONArray("audioBands") ?: JSONArray()
        val bands = (0 until 5).map { i -> bandsArr.optInt(i, 0) }

        val bubblesArr = o.optJSONArray("bubbles") ?: JSONArray()
        val bubbles = ArrayList<RemoteBubble>(bubblesArr.length())
        for (i in 0 until bubblesArr.length()) {
            val b = bubblesArr.optJSONObject(i) ?: continue
            val actsArr = b.optJSONArray("actions") ?: JSONArray()
            val actions = ArrayList<BubbleAction>(actsArr.length())
            for (j in 0 until actsArr.length()) {
                val a = actsArr.optJSONObject(j) ?: continue
                actions.add(
                    BubbleAction(
                        id = a.optString("id"),
                        label = a.optString("label"),
                        primary = a.optBoolean("primary", false),
                    )
                )
            }
            bubbles.add(
                RemoteBubble(
                    index = b.optInt("index", i),
                    badge = b.optString("badge", ""),
                    title = b.optString("title", ""),
                    text = b.optString("text", ""),
                    style = b.optString("style", "normal"),
                    colorSwatch = b.optString("colorSwatch").takeIf { !b.isNull("colorSwatch") && it.isNotEmpty() },
                    accentBorder = b.optString("accentBorder").takeIf { !b.isNull("accentBorder") && it.isNotEmpty() },
                    actions = actions,
                    copyableText = b.optString("copyableText").takeIf { !b.isNull("copyableText") && it.isNotEmpty() },
                    clickable = b.optBoolean("clickable", false),
                    isBreak = b.optBoolean("isBreak", false),
                    copied = b.optBoolean("copied", false),
                )
            )
        }

        val hudArr = o.optJSONArray("hudRows") ?: JSONArray()
        val hudRows = ArrayList<HudRow>(hudArr.length())
        for (i in 0 until hudArr.length()) {
            val r = hudArr.optJSONObject(i) ?: continue
            hudRows.add(
                HudRow(
                    label = r.optString("label", ""),
                    pct = if (r.isNull("pct")) null else r.optDouble("pct", 0.0).toFloat(),
                    value = r.optString("value", ""),
                    level = r.optString("level", "ok"),
                    isBar = r.optBoolean("isBar", false),
                )
            )
        }

        val partArr = o.optJSONArray("particles") ?: JSONArray()
        val particles = ArrayList<FloatingParticle>(partArr.length())
        for (i in 0 until partArr.length()) {
            val p = partArr.optJSONObject(i) ?: continue
            particles.add(
                FloatingParticle(
                    sym = p.optString("sym", "✦"),
                    colorHex = p.optString("color", "#7dd3fc"),
                    xOffset = p.optDouble("xOffset", 0.0).toFloat(),
                    ageMs = p.optLong("ageMs", 0L),
                )
            )
        }

        return RemoteState(
            lang = o.optString("lang", "ru"),
            pcDarkTheme = o.optBoolean("pcDarkTheme", true),
            skinId = o.optString("skinId", "clawd"),
            skinName = o.optString("skinName", "Clawd"),
            skinAccent = o.optString("skinAccent", "#50a8eb"),
            sleeping = o.optBoolean("sleeping", false),
            dnd = o.optBoolean("dnd", false),
            awayActive = o.optBoolean("awayActive", false),
            soundMode = o.optString("soundMode", "pc"),
            miniPlayerEnabled = o.optBoolean("miniPlayerEnabled", true),
            sysMonitorEnabled = o.optBoolean("sysMonitorEnabled", false),
            activity = act,
            audioBands = bands,
            bubbles = bubbles,
            hudRows = hudRows,
            particles = particles,
            notifCount = o.optInt("notifCount", 0),
            clipCount = o.optInt("clipCount", 0),
            sysVolume = if (o.isNull("sysVolume")) null else o.optInt("sysVolume", -1).takeIf { it in 0..100 },
            sysMuted = o.optBoolean("sysMuted", false),
        )
    }

    private fun parseHub(o: JSONObject): RemoteHub {
        val notifsArr = o.optJSONArray("notifs") ?: JSONArray()
        val notifs = ArrayList<HubNotifItem>(notifsArr.length())
        for (i in 0 until notifsArr.length()) {
            val n = notifsArr.optJSONObject(i) ?: continue
            notifs.add(
                HubNotifItem(
                    index = n.optInt("index", i),
                    appName = n.optString("appName", ""),
                    title = n.optString("title", ""),
                    body = n.optString("body", ""),
                    timeStr = n.optString("timeStr", ""),
                    copied = n.optBoolean("copied", false),
                )
            )
        }

        val clipsArr = o.optJSONArray("clips") ?: JSONArray()
        val clips = ArrayList<HubClipItem>(clipsArr.length())
        for (i in 0 until clipsArr.length()) {
            val c = clipsArr.optJSONObject(i) ?: continue
            clips.add(
                HubClipItem(
                    index = c.optInt("index", i),
                    text = c.optString("text", ""),
                    timeStr = c.optString("timeStr", ""),
                    copied = c.optBoolean("copied", false),
                )
            )
        }

        val sObj = o.optJSONObject("stats") ?: JSONObject()
        val histArr = sObj.optJSONArray("history") ?: JSONArray()
        val hist = ArrayList<HubDayHistory>(histArr.length())
        for (i in 0 until histArr.length()) {
            val d = histArr.optJSONObject(i) ?: continue
            hist.add(
                HubDayHistory(
                    date = d.optString("date", ""),
                    workSec = d.optLong("workSec", 0L),
                    workText = d.optString("workText", ""),
                    restSec = d.optLong("restSec", 0L),
                    restText = d.optString("restText", ""),
                    breaks = d.optInt("breaks", 0),
                )
            )
        }
        val stats = HubStats(
            workSec = sObj.optLong("workSec", 0L),
            workText = sObj.optString("workText", "0 мин"),
            restSec = sObj.optLong("restSec", 0L),
            restText = sObj.optString("restText", "0 мин"),
            breaks = sObj.optInt("breaks", 0),
            activeWorkMin = sObj.optLong("activeWorkMin", 0L),
            breakIntervalMin = sObj.optInt("breakIntervalMin", 45),
            history = hist,
        )

        val tObj = o.optJSONObject("typing") ?: JSONObject()
        val topArr = tObj.optJSONArray("top") ?: JSONArray()
        val top = ArrayList<HubTypingRecord>(topArr.length())
        for (i in 0 until topArr.length()) {
            val r = topArr.optJSONObject(i) ?: continue
            top.add(
                HubTypingRecord(
                    cpm = r.optInt("cpm", 0),
                    keys = r.optInt("keys", 0),
                    durationSec = r.optLong("durationSec", 0L),
                    timeStr = r.optString("timeStr", ""),
                )
            )
        }
        val typing = HubTyping(
            todayAvgCpm = tObj.optInt("todayAvgCpm", 0),
            todayBestCpm = tObj.optInt("todayBestCpm", 0),
            todaySessions = tObj.optInt("todaySessions", 0),
            top = top,
        )

        return RemoteHub(notifs = notifs, clips = clips, stats = stats, typing = typing)
    }
}
