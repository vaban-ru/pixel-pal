package ru.vaban.pixelpal.local

import android.app.PendingIntent
import android.content.ClipData
import android.content.ClipboardManager
import android.content.Context
import androidx.compose.ui.graphics.ImageBitmap
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.isActive
import kotlinx.coroutines.launch
import ru.vaban.pixelpal.audio.ChipSoundSynth
import ru.vaban.pixelpal.engine.CompanionMood
import ru.vaban.pixelpal.engine.CompiledSkin
import ru.vaban.pixelpal.engine.IdleSceneKind
import ru.vaban.pixelpal.engine.PixelStage
import ru.vaban.pixelpal.engine.RenderState
import ru.vaban.pixelpal.engine.SkinRepository
import ru.vaban.pixelpal.model.BubbleAction
import ru.vaban.pixelpal.model.FloatingParticle
import ru.vaban.pixelpal.model.HubClipItem
import ru.vaban.pixelpal.model.HubNotifItem
import ru.vaban.pixelpal.model.HubStats
import ru.vaban.pixelpal.model.HubTyping
import ru.vaban.pixelpal.model.HudRow
import ru.vaban.pixelpal.model.RemoteActivity
import ru.vaban.pixelpal.model.RemoteBubble
import ru.vaban.pixelpal.model.RemoteHub
import ru.vaban.pixelpal.model.RemoteState
import ru.vaban.pixelpal.ui.defaultAppLang
import ru.vaban.pixelpal.ui.tr
import java.text.SimpleDateFormat
import java.util.Calendar
import java.util.Date
import java.util.Locale
import kotlin.math.cos
import kotlin.math.max
import kotlin.math.sin
import kotlin.random.Random

/**
 * Fully autonomous Android companion engine.
 * Runs locally when PC is disconnected or when running in standalone phone mode:
 * - 180x158 pixel-art renderer (all 5 built-in skins + cached custom PC skin + accessories)
 * - Natural life: blinking, breathing, gaze, 8 idle mini-scenes, tap escalations & punishments, shake
 * - Phone notifications, phone media player, battery/charging/Wi-Fi reactions, phone system HUD
 */
class LocalCompanionEngine(
    private val context: Context,
    val skinRepo: SkinRepository,
) {
    private val scope = CoroutineScope(SupervisorJob() + Dispatchers.Default)
    private val stage = PixelStage()
    private val rng = Random(System.currentTimeMillis())

    private val _state = MutableStateFlow(RemoteState(lang = defaultAppLang()))
    val state: StateFlow<RemoteState> = _state.asStateFlow()

    private val _hub = MutableStateFlow(RemoteHub())
    val hub: StateFlow<RemoteHub> = _hub.asStateFlow()

    private val _frame = MutableStateFlow<ImageBitmap?>(null)
    val frame: StateFlow<ImageBitmap?> = _frame.asStateFlow()

    private var compiledSkin: CompiledSkin = skinRepo.loadSkin("clawd")
    private var equippedAccessory: String? = null
    private var lang: String = defaultAppLang()
    private var dnd: Boolean = false
    private var awayActive: Boolean = false
    private var sysMonitorEnabled: Boolean = true
    private var soundEnabled: Boolean = true

    // Live animation & mood state
    private val startMs = System.currentTimeMillis()
    private var mood = CompanionMood.Neutral
    private var moodUntilMs = 0L
    private var blinkStage = 0
    private var blinkTimerMs = 0L
    private var nextBlinkMs = System.currentTimeMillis() + 2200L
    private var gazeX = 0f
    private var gazeY = 0f
    private var targetGazeX = 0f
    private var targetGazeY = 0f
    private var nextGazeMs = System.currentTimeMillis() + 3000L
    private var shakeUntilMs = 0L
    private var glitchUntilMs = 0L
    private var hopOffset = 0f
    private var hopVel = 0f
    private var walkX = 0f
    private var walkDir = 0

    // Idle mini-scenes
    private var idleScene = IdleSceneKind.None
    private var sceneStartMs = 0L
    private var sceneDurMs = 0L
    private var nextSceneMs = System.currentTimeMillis() + 10_000L
    private var butterflyPos: IntArray? = null

    // Poking & punishments
    private val pokeTimes = ArrayDeque<Long>()
    private var lastPunishIdx = 0

    // Bubbles & particles & Hub history
    private data class InternalBubble(
        val badge: String,
        val title: String,
        val text: String,
        val style: String = "normal",
        val accentBorder: String? = null,
        val actions: List<BubbleAction> = emptyList(),
        val copyableText: String? = null,
        val contentIntent: PendingIntent? = null,
        val isBreak: Boolean = false,
        val expiresAtMs: Long? = null,
        var copiedUntilMs: Long = 0L,
    )

    private data class InternalParticle(
        val sym: String,
        val colorHex: String,
        val xOffset: Float,
        val bornMs: Long,
    )

    private data class InternalNotif(
        val appName: String,
        val title: String,
        val body: String,
        val timeStr: String,
        val intent: PendingIntent?,
        var copiedUntilMs: Long = 0L,
    )

    private data class InternalClip(
        val text: String,
        val timeStr: String,
        var copiedUntilMs: Long = 0L,
    )

    private val lock = Any()
    private val bubbles = ArrayList<InternalBubble>()
    private val particles = ArrayList<InternalParticle>()
    private val notifHistory = ArrayDeque<InternalNotif>()
    private val clipHistory = ArrayDeque<InternalClip>()
    private var hudRows: List<HudRow> = emptyList()
    private var mediaState = PhoneMediaState()
    private var sessionActiveSec = 0L
    private var sessionBreaks = 0
    private var greeted = false
    private var running = false
    private var tickJob: Job? = null
    private var notifJob: Job? = null
    private var telemetry: PhoneTelemetry? = null

    fun configure(
        skinId: String,
        accessory: String?,
        langCode: String,
        sysMonitorOn: Boolean,
        soundOn: Boolean,
    ) {
        synchronized(lock) {
            if (compiledSkin.id != skinId && !(skinId == "pc_synced" && compiledSkin.id.isNotEmpty())) {
                compiledSkin = skinRepo.loadSkin(skinId)
            } else if (skinId == "pc_synced") {
                compiledSkin = skinRepo.loadSkin("pc_synced")
            }
            equippedAccessory = accessory?.takeIf { it.isNotBlank() && it != "none" }
            lang = langCode
            sysMonitorEnabled = sysMonitorOn
            soundEnabled = soundOn
        }
    }

    fun setSkin(skinId: String) {
        synchronized(lock) {
            compiledSkin = skinRepo.loadSkin(skinId)
        }
    }

    fun setAccessory(accessory: String?) {
        synchronized(lock) {
            equippedAccessory = accessory?.takeIf { it.isNotBlank() && it != "none" }
        }
    }

    fun start() {
        if (running) return
        running = true

        val tel = PhoneTelemetry(context) { ev -> handlePhoneEvent(ev) }
        tel.start()
        telemetry = tel

        synchronized(lock) {
            if (!greeted) {
                greeted = true
                triggerGreetingLocked()
            }
        }

        notifJob = scope.launch {
            PhoneBridge.notifications.collect { n ->
                handlePhoneNotification(n)
            }
        }

        tickJob = scope.launch {
            var lastHudMs = 0L
            var lastSecMs = System.currentTimeMillis()
            var lastClipCheckMs = 0L
            var lastClipText = ""

            while (isActive && running) {
                val now = System.currentTimeMillis()

                // Poll phone media + HUD metrics every 2s
                if (now - lastHudMs >= 2000L) {
                    lastHudMs = now
                    PhoneBridge.pollMediaFallback(context)
                    val m = PhoneBridge.media.value
                    val rows = tel.sampleHudRows(lang)
                    synchronized(lock) {
                        mediaState = m
                        hudRows = rows
                    }
                }

                // Sample phone clipboard passively every 4s (works when app is foreground!)
                if (now - lastClipCheckMs >= 4000L) {
                    lastClipCheckMs = now
                    val clip = readClipboardSafe()
                    if (!clip.isNullOrBlank() && clip != lastClipText) {
                        lastClipText = clip
                        synchronized(lock) {
                            val timeStr = SimpleDateFormat("HH:mm", Locale.getDefault()).format(Date(now))
                            clipHistory.removeAll { it.text == clip }
                            clipHistory.addFirst(InternalClip(clip.take(280), timeStr))
                            while (clipHistory.size > 30) clipHistory.removeLast()
                        }
                    }
                }

                if (now - lastSecMs >= 1000L) {
                    lastSecMs = now
                    synchronized(lock) {
                        if (!awayActive && !dnd) sessionActiveSec++
                    }
                }

                val sleepDelay = synchronized(lock) {
                    stepAndRenderLocked(now)
                }
                delay(sleepDelay)
            }
        }
    }

    fun stop() {
        running = false
        tickJob?.cancel()
        notifJob?.cancel()
        telemetry?.stop()
        telemetry = null
    }

    // ---- User Interactions ----
    fun tapPet() {
        synchronized(lock) {
            val now = System.currentTimeMillis()
            playSfxLocked("click")
            hopVel = -165f
            pokeTimes.addLast(now)
            while (pokeTimes.isNotEmpty() && now - pokeTimes.first() > 9000L) {
                pokeTimes.removeFirst()
            }
            val count = pokeTimes.size
            when {
                count <= 2 -> {
                    setMoodLocked(if (count == 1) CompanionMood.Happy else CompanionMood.Wink, 2400L)
                    spawnParticleLocked(if (count == 1) "♥" else "✦", if (count == 1) "#ff5c93" else "#fde047")
                    val linesRu = listOf("Привет!", "Хе-хе, щекотно!", "Я на посту.", "Всё под контролем!", "Мур? Нет, бип-буп.")
                    val linesEn = listOf("Hey there!", "Hehe, tickles!", "On duty!", "All systems go!", "Beep-boop!")
                    pushBubbleLocked(
                        InternalBubble(
                            badge = "",
                            title = "",
                            text = pick(linesRu, linesEn),
                            expiresAtMs = now + 3500L,
                        )
                    )
                }
                count in 3..4 -> {
                    setMoodLocked(CompanionMood.Angry, 3500L)
                    shakeUntilMs = now + 350L
                    spawnParticleLocked("💢", "#ef4444")
                    val linesRu = listOf("Руки убери, я занят.", "Ещё пару раз тыкнешь — я за себя не ручаюсь!", "Хватит в меня тыкать!")
                    val linesEn = listOf("Hands off, I'm busy.", "Poke me again and I won't be responsible!", "Stop poking me!")
                    pushBubbleLocked(
                        InternalBubble(
                            badge = "",
                            title = "",
                            text = pick(linesRu, linesEn),
                            expiresAtMs = now + 4000L,
                        )
                    )
                }
                else -> {
                    pokeTimes.clear()
                    lastPunishIdx = (lastPunishIdx + 1) % 3
                    when (lastPunishIdx) {
                        0 -> {
                            // Fake BSOD
                            setMoodLocked(CompanionMood.Glitch, 4800L)
                            glitchUntilMs = now + 2600L
                            playSfxLocked("break_escalated")
                            pushBubbleLocked(
                                InternalBubble(
                                    badge = "BSOD :(",
                                    title = tr(lang, "КРИТИЧЕСКАЯ ОШИБКА ТЫКА", "CRITICAL POKE EXCEPTION"),
                                    text = tr(
                                        lang,
                                        "Питомец перегружен вашими пальцами. Перезагрузка терпения… 99%",
                                        "Companion overwhelmed by poking. Rebooting patience… 99%",
                                    ),
                                    style = "bsod",
                                    expiresAtMs = now + 5000L,
                                )
                            )
                        }
                        1 -> {
                            // Glitch protest
                            setMoodLocked(CompanionMood.Glitch, 4200L)
                            glitchUntilMs = now + 3500L
                            shakeUntilMs = now + 600L
                            spawnParticleLocked("⚡", "#22d3ee")
                            pushBubbleLocked(
                                InternalBubble(
                                    badge = tr(lang, "СБОЙ", "GLITCH"),
                                    title = "",
                                    text = tr(lang, "Д-д-дотыкался!! Пиксели рассыпаются!!", "Y-you broke my pixels!!"),
                                    accentBorder = "#ef4444",
                                    expiresAtMs = now + 4500L,
                                )
                            )
                        }
                        else -> {
                            // Strike
                            setMoodLocked(CompanionMood.Suspicious, 4500L)
                            pushBubbleLocked(
                                InternalBubble(
                                    badge = tr(lang, "ЗАБАСТОВКА", "ON STRIKE"),
                                    title = "",
                                    text = tr(
                                        lang,
                                        "Объявляю забастовку! Никаких улыбок ближайшие 5 секунд.",
                                        "Going on strike! Zero smiles for the next 5 seconds.",
                                    ),
                                    accentBorder = "#f59e0b",
                                    expiresAtMs = now + 4500L,
                                )
                            )
                        }
                    }
                }
            }
        }
    }

    fun shakePet() {
        synchronized(lock) {
            val now = System.currentTimeMillis()
            shakeUntilMs = now + 650L
            setMoodLocked(CompanionMood.Dizzy, 4200L)
            playSfxLocked("click")
            spawnParticleLocked("💫", "#facc15")
            val ru = listOf("Ой-ой, укачало!", "Хватит трясти телефон, звёздочки в глазах!", "Турбулентность!! Держитесь!")
            val en = listOf("Whoa, so dizzy!", "Stop shaking the phone, seeing stars!", "Turbulence!! Hold on!")
            pushBubbleLocked(
                InternalBubble(
                    badge = tr(lang, "УКАЧАЛО!", "SO DIZZY!"),
                    title = "",
                    text = pick(ru, en),
                    expiresAtMs = now + 4000L,
                )
            )
        }
    }

    fun closeBubble(idx: Int) {
        synchronized(lock) {
            if (idx in bubbles.indices) bubbles.removeAt(idx)
        }
    }

    fun copyBubble(idx: Int) {
        synchronized(lock) {
            val b = bubbles.getOrNull(idx) ?: return
            b.copiedUntilMs = System.currentTimeMillis() + 1200L
        }
    }

    fun clickBubbleBody(idx: Int) {
        val intent = synchronized(lock) {
            val b = bubbles.getOrNull(idx) ?: return
            val pi = b.contentIntent
            bubbles.removeAt(idx)
            pi
        }
        try {
            intent?.send()
        } catch (_: Throwable) {
        }
    }

    fun triggerBubbleAction(idx: Int, actionId: String) {
        synchronized(lock) {
            if (idx in bubbles.indices) bubbles.removeAt(idx)
            if (actionId == "away_cancel") {
                awayActive = false
                setMoodLocked(CompanionMood.Happy, 2200L)
            }
        }
    }

    fun mediaControl(cmd: String) {
        PhoneBridge.sendMediaCommand(context, cmd)
    }

    fun toggleDnd() {
        synchronized(lock) {
            dnd = !dnd
            if (dnd) {
                bubbles.clear()
                idleScene = IdleSceneKind.None
            } else {
                setMoodLocked(CompanionMood.Happy, 2000L)
            }
        }
    }

    fun toggleAway() {
        synchronized(lock) {
            awayActive = !awayActive
            if (awayActive) {
                sessionBreaks++
                setMoodLocked(CompanionMood.Sleepy, 0L)
                pushBubbleLocked(
                    InternalBubble(
                        badge = tr(lang, "ПЕРЕРЫВ", "BREAK"),
                        title = "",
                        text = tr(lang, "Отдыхай, я присмотрю за экраном.", "Take a breather, I'll watch the desk."),
                        actions = listOf(BubbleAction("away_cancel", tr(lang, "Я вернулся", "I'm back"), primary = true)),
                        isBreak = true,
                    )
                )
            } else {
                bubbles.removeAll { it.isBreak }
                setMoodLocked(CompanionMood.Happy, 2500L)
            }
        }
    }

    fun resetBreak() {
        synchronized(lock) {
            sessionActiveSec = 0L
            awayActive = false
            bubbles.removeAll { it.isBreak }
            setMoodLocked(CompanionMood.Happy, 2000L)
            playSfxLocked("click")
        }
    }

    fun toggleSysMonitor(): Boolean {
        return synchronized(lock) {
            sysMonitorEnabled = !sysMonitorEnabled
            sysMonitorEnabled
        }
    }

    fun clearHub(tab: String) {
        synchronized(lock) {
            when (tab) {
                "notifs" -> notifHistory.clear()
                "clip" -> clipHistory.clear()
            }
        }
    }

    fun clickHubNotif(idx: Int) {
        val pi = synchronized(lock) { notifHistory.getOrNull(idx)?.intent }
        try {
            pi?.send()
        } catch (_: Throwable) {
        }
    }

    fun copyHubNotif(idx: Int) {
        synchronized(lock) {
            notifHistory.getOrNull(idx)?.copiedUntilMs = System.currentTimeMillis() + 1000L
        }
    }

    fun copyHubClip(idx: Int) {
        synchronized(lock) {
            clipHistory.getOrNull(idx)?.copiedUntilMs = System.currentTimeMillis() + 900L
        }
    }

    // ---- Incoming Phone Events ----
    private fun handlePhoneNotification(n: PhoneNotificationEvent) {
        synchronized(lock) {
            notifHistory.addFirst(
                InternalNotif(
                    appName = n.appName,
                    title = n.title,
                    body = n.body,
                    timeStr = n.timeStr,
                    intent = n.contentIntent,
                )
            )
            while (notifHistory.size > 40) notifHistory.removeLast()

            if (dnd) return
            val now = System.currentTimeMillis()
            playSfxLocked("notify")
            setMoodLocked(CompanionMood.Surprised, 2200L)
            spawnParticleLocked("✉", "#38bdf8")
            val copyText = listOf(n.title, n.body).filter { it.isNotBlank() }.joinToString(": ")
            pushBubbleLocked(
                InternalBubble(
                    badge = n.appName.uppercase(),
                    title = n.title,
                    text = n.body,
                    copyableText = copyText.ifBlank { null },
                    contentIntent = n.contentIntent,
                    expiresAtMs = now + 7000L,
                )
            )
        }
    }

    private fun handlePhoneEvent(ev: PhoneEvent) {
        synchronized(lock) {
            if (dnd && ev !is PhoneEvent.PhysicalShake) return
            val now = System.currentTimeMillis()
            when (ev) {
                is PhoneEvent.PhysicalShake -> {
                    // Release lock-reentrancy cleanly by running shake logic inline
                    shakeUntilMs = now + 650L
                    setMoodLocked(CompanionMood.Dizzy, 4200L)
                    playSfxLocked("click")
                    spawnParticleLocked("💫", "#facc15")
                    pushBubbleLocked(
                        InternalBubble(
                            badge = tr(lang, "УКАЧАЛО!", "SO DIZZY!"),
                            title = "",
                            text = tr(lang, "Ой-ой, не тряси телефон! Всё кружится!", "Whoa, don't shake the phone!"),
                            expiresAtMs = now + 4000L,
                        )
                    )
                }
                is PhoneEvent.PowerChanged -> {
                    playSfxLocked("notify")
                    if (ev.charging) {
                        setMoodLocked(CompanionMood.Excited, 3200L)
                        spawnParticleLocked("⚡", "#4ade80")
                        pushBubbleLocked(
                            InternalBubble(
                                badge = tr(lang, "ЗАРЯДКА", "CHARGING"),
                                title = "",
                                text = tr(lang, "О, вкусное электричество! (${ev.pct}%)", "Yum, fresh electricity! (${ev.pct}%)"),
                                accentBorder = "#4ade80",
                                expiresAtMs = now + 4500L,
                            )
                        )
                    } else {
                        setMoodLocked(CompanionMood.Surprised, 2600L)
                        pushBubbleLocked(
                            InternalBubble(
                                badge = tr(lang, "БАТАРЕЯ", "BATTERY"),
                                title = "",
                                text = tr(lang, "Отключили от розетки — живём на ${ev.pct}%!", "Unplugged — running on ${ev.pct}%!"),
                                expiresAtMs = now + 4000L,
                            )
                        )
                    }
                }
                is PhoneEvent.BatteryFull -> {
                    setMoodLocked(CompanionMood.Happy, 3500L)
                    spawnParticleLocked("✦", "#4ade80")
                    pushBubbleLocked(
                        InternalBubble(
                            badge = "100%",
                            title = "",
                            text = tr(lang, "Заряжен под завязку! Можно покорять мир.", "Fully charged! Ready for anything."),
                            accentBorder = "#4ade80",
                            expiresAtMs = now + 5000L,
                        )
                    )
                }
                is PhoneEvent.BatteryLow -> {
                    playSfxLocked(if (ev.critical) "break_escalated" else "break_soft")
                    setMoodLocked(CompanionMood.Sad, 4000L)
                    pushBubbleLocked(
                        InternalBubble(
                            badge = "${ev.pct}%",
                            title = tr(lang, "САДИТСЯ БАТАРЕЯ", "LOW BATTERY"),
                            text = if (ev.critical) {
                                tr(lang, "Критически мало заряда! Поставь на зарядку, а то усну.", "Critically low! Plug me in before I pass out.")
                            } else {
                                tr(lang, "Осталось ${ev.pct}% заряда — скоро понадобится кабель.", "Down to ${ev.pct}% — might need a charger soon.")
                            },
                            style = if (ev.critical) "escalated" else "normal",
                            accentBorder = if (ev.critical) "#ef4444" else "#f59e0b",
                            expiresAtMs = now + 6500L,
                        )
                    )
                }
                is PhoneEvent.WifiChanged -> {
                    if (!ev.connected) {
                        setMoodLocked(CompanionMood.Suspicious, 3000L)
                        pushBubbleLocked(
                            InternalBubble(
                                badge = "WI-FI",
                                title = "",
                                text = tr(lang, "Пропал Wi-Fi… сижу тут в оффлайне.", "Lost Wi-Fi… chilling offline."),
                                accentBorder = "#f59e0b",
                                expiresAtMs = now + 4500L,
                            )
                        )
                    } else {
                        setMoodLocked(CompanionMood.Happy, 2200L)
                        spawnParticleLocked("✦", "#38bdf8")
                    }
                }
            }
        }
    }

    // ---- Main Animation & State Step ----
    private fun stepAndRenderLocked(now: Long): Long {
        val vfxTime = (now - startMs) / 1000f

        // Expire mood, bubbles, particles
        if (moodUntilMs > 0L && now >= moodUntilMs) {
            mood = CompanionMood.Neutral
            moodUntilMs = 0L
        }
        bubbles.removeAll { it.expiresAtMs != null && now >= it.expiresAtMs }
        particles.removeAll { now - it.bornMs > 1300L }

        val isAsleep = dnd || awayActive

        // Blinking
        if (!isAsleep) {
            if (blinkStage == 0 && now >= nextBlinkMs) {
                blinkStage = 1
                blinkTimerMs = now
            } else if (blinkStage == 1 && now - blinkTimerMs >= 55L) {
                blinkStage = 2
                blinkTimerMs = now
            } else if (blinkStage == 2 && now - blinkTimerMs >= 95L) {
                blinkStage = 0
                nextBlinkMs = now + rng.nextLong(2400L, 5800L)
            }
        } else {
            blinkStage = 0
        }

        // Wandering gaze
        if (!isAsleep && now >= nextGazeMs) {
            nextGazeMs = now + rng.nextLong(2200L, 5200L)
            targetGazeX = (rng.nextFloat() * 1.6f - 0.8f).coerceIn(-0.9f, 0.9f)
            targetGazeY = (rng.nextFloat() * 1.1f - 0.55f).coerceIn(-0.6f, 0.6f)
        }
        gazeX += (targetGazeX - gazeX) * 0.14f
        gazeY += (targetGazeY - gazeY) * 0.14f

        // Hop physics
        if (hopVel != 0f || hopOffset != 0f) {
            hopOffset += hopVel * 0.045f
            hopVel += 680f * 0.045f
            if (hopOffset >= 0f) {
                hopOffset = 0f
                hopVel = 0f
            }
        }

        // Idle mini-scenes
        var sceneProgress = 0f
        if (!isAsleep && !mediaState.playing && bubbles.isEmpty() && mood == CompanionMood.Neutral) {
            if (idleScene == IdleSceneKind.None && now >= nextSceneMs) {
                val pool = arrayOf(
                    IdleSceneKind.CoffeeBreak,
                    IdleSceneKind.ButterflyChase,
                    IdleSceneKind.Juggling,
                    IdleSceneKind.Stroll,
                    IdleSceneKind.ReadingChill,
                    IdleSceneKind.GamingHandheld,
                    IdleSceneKind.NapPillow,
                )
                idleScene = pool[rng.nextInt(pool.size)]
                sceneStartMs = now
                sceneDurMs = rng.nextLong(6500L, 11000L)
                walkDir = if (rng.nextBoolean()) 1 else -1
            }
        } else if (isAsleep) {
            idleScene = IdleSceneKind.None
            walkX = 0f
        }

        if (idleScene != IdleSceneKind.None) {
            sceneProgress = ((now - sceneStartMs).toFloat() / max(1L, sceneDurMs)).coerceIn(0f, 1f)
            if (sceneProgress >= 1f) {
                idleScene = IdleSceneKind.None
                butterflyPos = null
                walkX = 0f
                walkDir = 0
                nextSceneMs = now + rng.nextLong(14_000L, 26_000L)
            } else {
                when (idleScene) {
                    IdleSceneKind.ButterflyChase -> {
                        val bx = (90 + cos(vfxTime * 2.1) * 44.0).toInt()
                        val by = (48 + sin(vfxTime * 3.4) * 18.0).toInt()
                        butterflyPos = intArrayOf(bx, by)
                        targetGazeX = ((bx - 90) / 48f).coerceIn(-1f, 1f)
                        targetGazeY = ((by - 78) / 40f).coerceIn(-1f, 1f)
                    }
                    IdleSceneKind.Stroll -> {
                        walkX = (sin(sceneProgress * Math.PI * 2.0) * 18.0 * walkDir).toFloat()
                    }
                    else -> {
                        walkX *= 0.85f
                    }
                }
            }
        }

        // Synthetic smooth audio bands when phone music is playing
        val bands = FloatArray(5)
        if (!isAsleep && mediaState.playing) {
            for (i in 0 until 5) {
                val wave = 0.45f + 0.45f * sin(vfxTime * (5.2 + i * 1.7) + i * 1.3).toFloat()
                bands[i] = wave.coerceIn(0.12f, 0.95f)
            }
        }

        val bobY = if (isAsleep) {
            (sin(vfxTime * 1.4) * 1.2).toFloat()
        } else if (mediaState.playing) {
            (sin(vfxTime * 6.5) * 3.0).toFloat() + hopOffset
        } else {
            (sin(vfxTime * 2.2) * 2.0).toFloat() + hopOffset
        }

        val shakeX = if (now < shakeUntilMs) (sin(vfxTime * 48.0) * 5.0).toFloat() else 0f
        val glitch = if (now < glitchUntilMs) 0.85f else 0f
        val effMood = when {
            isAsleep -> CompanionMood.Sleepy
            idleScene == IdleSceneKind.NapPillow && mood == CompanionMood.Neutral -> CompanionMood.Sleepy
            idleScene == IdleSceneKind.Juggling && mood == CompanionMood.Neutral -> CompanionMood.Happy
            else -> mood
        }
        val talkPhase = if (!isAsleep && bubbles.isNotEmpty() && now % 340L < 170L) {
            if ((now / 170L) % 2L == 0L) 1 else 2
        } else 0

        val bodyFrame = when {
            isAsleep || effMood == CompanionMood.Sleepy -> "sleep"
            effMood == CompanionMood.Angry -> if ((vfxTime * 4.5f).toInt() % 2 == 0) "angry" else "bounce"
            effMood == CompanionMood.Happy || effMood == CompanionMood.Excited -> "happy"
            (vfxTime * 1.9f).toInt() % 2 == 0 -> "base"
            else -> "idle2"
        }

        val renderState = RenderState(
            mood = effMood,
            blinkStage = blinkStage,
            talkPhase = talkPhase,
            gazeX = if (isAsleep) 0f else gazeX,
            gazeY = if (isAsleep) 0f else gazeY,
            bobY = bobY,
            shakeX = shakeX,
            walkX = walkX,
            pupilSize = when (effMood) {
                CompanionMood.Surprised, CompanionMood.Excited, CompanionMood.Happy -> "L"
                CompanionMood.Focus, CompanionMood.Suspicious, CompanionMood.Angry -> "S"
                else -> "M"
            },
            bodyFrame = bodyFrame,
            idleScene = if (isAsleep) IdleSceneKind.None else idleScene,
            sceneProgress = sceneProgress,
            butterflyPos = butterflyPos,
            strollDir = walkDir,
            blushAlpha = if (effMood == CompanionMood.Heart) 0.85f else 0f,
            glitchIntensity = glitch,
            vfxTime = vfxTime,
            showShadow = true,
            showPillow = isAsleep || idleScene == IdleSceneKind.NapPillow,
            activity = if (mediaState.playing) "music" else "idle",
            isMusic = !isAsleep && mediaState.playing,
            showHeadphones = !isAsleep && mediaState.playing,
            audioBands = bands,
            equippedAccessory = equippedAccessory,
        )

        stage.render(compiledSkin, renderState)
        _frame.value = stage.toImageBitmap()

        // Emit RemoteState & RemoteHub snapshots
        _state.value = RemoteState(
            lang = lang,
            pcDarkTheme = true,
            skinId = compiledSkin.id,
            skinName = compiledSkin.name,
            skinAccent = compiledSkin.accent,
            sleeping = isAsleep,
            dnd = dnd,
            awayActive = awayActive,
            soundMode = "phone",
            miniPlayerEnabled = true,
            sysMonitorEnabled = sysMonitorEnabled,
            activity = RemoteActivity(
                kind = if (mediaState.playing) "music" else "idle",
                isMusic = mediaState.playing,
                hasMediaSession = mediaState.hasSession,
                mediaPlaying = mediaState.playing,
                mediaTitle = mediaState.title,
                mediaArtist = mediaState.artist,
            ),
            audioBands = bands.map { (it * 100f).toInt() },
            bubbles = bubbles.mapIndexed { idx, b ->
                RemoteBubble(
                    index = idx,
                    badge = b.badge,
                    title = b.title,
                    text = b.text,
                    style = b.style,
                    colorSwatch = null,
                    accentBorder = b.accentBorder,
                    actions = b.actions,
                    copyableText = b.copyableText,
                    clickable = b.contentIntent != null,
                    isBreak = b.isBreak,
                    copied = now < b.copiedUntilMs,
                )
            },
            hudRows = if (sysMonitorEnabled) hudRows else emptyList(),
            particles = particles.map { p ->
                FloatingParticle(p.sym, p.colorHex, p.xOffset, now - p.bornMs)
            },
            notifCount = notifHistory.size,
            clipCount = clipHistory.size,
        )

        _hub.value = RemoteHub(
            notifs = notifHistory.mapIndexed { idx, n ->
                HubNotifItem(idx, n.appName, n.title, n.body, n.timeStr, now < n.copiedUntilMs)
            },
            clips = clipHistory.mapIndexed { idx, c ->
                HubClipItem(idx, c.text, c.timeStr, now < c.copiedUntilMs)
            },
            stats = HubStats(
                workSec = sessionActiveSec,
                workText = formatDur(sessionActiveSec, lang),
                restSec = 0L,
                restText = formatDur(0L, lang),
                breaks = sessionBreaks,
                activeWorkMin = sessionActiveSec / 60L,
                breakIntervalMin = 45,
                history = emptyList(),
            ),
            typing = HubTyping(),
        )

        return if (isAsleep && bubbles.isEmpty()) 110L else 48L
    }

    private fun triggerGreetingLocked() {
        val now = System.currentTimeMillis()
        val h = Calendar.getInstance().get(Calendar.HOUR_OF_DAY)
        val text = when (h) {
            in 5..11 -> tr(lang, "Доброе утро! Я на связи прямо с телефона.", "Good morning! Running standalone on your phone.")
            in 12..17 -> tr(lang, "Привет! Живу автономно на телефоне.", "Hey! Running standalone on your phone.")
            in 18..22 -> tr(lang, "Добрый вечер! Составлю компанию на столе.", "Good evening! Keeping you company on the desk.")
            else -> tr(lang, "Ночная смена! Я тихонько рядом.", "Night shift! Quietly keeping watch.")
        }
        idleScene = IdleSceneKind.WaveHello
        sceneStartMs = now
        sceneDurMs = 4200L
        setMoodLocked(CompanionMood.Happy, 3800L)
        pushBubbleLocked(
            InternalBubble(
                badge = tr(lang, "АВТОНОМНО", "STANDALONE"),
                title = "",
                text = text,
                expiresAtMs = now + 4800L,
            )
        )
    }

    private fun setMoodLocked(m: CompanionMood, durMs: Long) {
        mood = m
        moodUntilMs = if (durMs > 0L) System.currentTimeMillis() + durMs else 0L
    }

    private fun pushBubbleLocked(b: InternalBubble) {
        if (bubbles.size >= 3) bubbles.removeAt(0)
        bubbles.add(b)
    }

    private fun spawnParticleLocked(sym: String, colorHex: String) {
        if (particles.size >= 10) particles.removeAt(0)
        particles.add(InternalParticle(sym, colorHex, (rng.nextFloat() - 0.5f) * 0.65f, System.currentTimeMillis()))
    }

    private fun playSfxLocked(kind: String) {
        if (soundEnabled && !dnd) ChipSoundSynth.play(kind)
    }

    private fun pick(ru: List<String>, en: List<String>): String {
        val list = if (lang == "en") en else ru
        return list[rng.nextInt(list.size)]
    }

    private fun readClipboardSafe(): String? {
        return try {
            val cm = context.getSystemService(Context.CLIPBOARD_SERVICE) as? ClipboardManager ?: return null
            val clip = cm.primaryClip ?: return null
            if (clip.itemCount > 0) clip.getItemAt(0).coerceToText(context)?.toString()?.trim() else null
        } catch (_: Throwable) {
            null
        }
    }

    private fun formatDur(sec: Long, lang: String): String {
        val m = sec / 60L
        val h = m / 60L
        val mm = m % 60L
        return if (lang == "en") {
            if (h > 0) "${h}h ${mm}m" else "${mm}m"
        } else {
            if (h > 0) "$h ч $mm мин" else "$mm мин"
        }
    }
}
