package ru.vaban.pixelpal.ui

import android.content.ClipData
import android.content.ClipboardManager
import android.content.Context
import androidx.compose.animation.core.animateDpAsState
import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.animation.core.tween
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.gestures.detectDragGestures
import androidx.compose.foundation.gestures.detectTapGestures
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.offset
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.safeDrawingPadding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.rounded.Check
import androidx.compose.material.icons.rounded.Close
import androidx.compose.material.icons.rounded.Coffee
import androidx.compose.material.icons.rounded.ContentCopy
import androidx.compose.material.icons.rounded.DoNotDisturbOn
import androidx.compose.material.icons.rounded.Inbox
import androidx.compose.material.icons.rounded.MonitorHeart
import androidx.compose.material.icons.rounded.Pause
import androidx.compose.material.icons.rounded.PlayArrow
import androidx.compose.material.icons.rounded.RestartAlt
import androidx.compose.material.icons.rounded.SkipNext
import androidx.compose.material.icons.rounded.SkipPrevious
import androidx.compose.material.icons.rounded.Tune
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableFloatStateOf
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableLongStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.scale
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.FilterQuality
import androidx.compose.ui.graphics.ImageBitmap
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.IntOffset
import androidx.compose.ui.unit.IntSize
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import kotlinx.coroutines.delay
import ru.vaban.pixelpal.model.ConnectionStatus
import ru.vaban.pixelpal.model.FloatingParticle
import ru.vaban.pixelpal.model.HudRow
import ru.vaban.pixelpal.model.LocalDisplaySettings
import ru.vaban.pixelpal.model.RemoteBubble
import ru.vaban.pixelpal.model.RemoteState
import ru.vaban.pixelpal.ui.theme.DisplayPalette
import ru.vaban.pixelpal.ui.theme.parseHexColor
import java.text.SimpleDateFormat
import java.util.Calendar
import java.util.Date
import java.util.Locale
import kotlin.math.abs
import kotlin.math.min
import kotlin.math.roundToInt

private val BURN_IN_STEPS = listOf(
    0 to 0, 5 to 2, 8 to 5, 5 to 8,
    0 to 6, -5 to 8, -8 to 5, -5 to 2,
    -6 to -3, -3 to -7, 3 to -7, 6 to -3,
)

@Composable
fun DisplayScreen(
    palette: DisplayPalette,
    status: ConnectionStatus,
    isStandalone: Boolean,
    pcName: String,
    state: RemoteState,
    petFrame: ImageBitmap?,
    cachedSleepFrame: ImageBitmap?,
    localSettings: LocalDisplaySettings,
    onTapPet: () -> Unit,
    onShakePet: () -> Unit,
    onCloseBubble: (Int) -> Unit,
    onCopyBubble: (Int) -> Unit,
    onClickBubbleBody: (Int) -> Unit,
    onBubbleAction: (Int, String) -> Unit,
    onMediaControl: (String) -> Unit,
    onToggleDnd: () -> Unit,
    onToggleAway: () -> Unit,
    onResetBreak: () -> Unit,
    onToggleSysMonitor: () -> Unit,
    onOpenHub: () -> Unit,
    onOpenSettings: () -> Unit,
) {
    val lang = state.lang
    val isLive = isStandalone || status == ConnectionStatus.CONNECTED
    val ctx = LocalContext.current

    var nowMs by remember { mutableLongStateOf(System.currentTimeMillis()) }
    var burnInStep by remember { mutableIntStateOf(0) }
    var wakeBrightUntil by remember { mutableLongStateOf(0L) }

    LaunchedEffect(Unit) {
        while (true) {
            nowMs = System.currentTimeMillis()
            delay(1000L)
        }
    }

    LaunchedEffect(localSettings.burnInProtection) {
        while (localSettings.burnInProtection) {
            delay(60_000L)
            burnInStep = (burnInStep + 1) % BURN_IN_STEPS.size
        }
        burnInStep = 0
    }

    val (shiftXTarget, shiftYTarget) = if (localSettings.burnInProtection) {
        BURN_IN_STEPS[burnInStep]
    } else {
        0 to 0
    }
    val shiftX by animateDpAsState(targetValue = shiftXTarget.dp, animationSpec = tween(1400), label = "bx")
    val shiftY by animateDpAsState(targetValue = shiftYTarget.dp, animationSpec = tween(1400), label = "by")

    val cal = remember(nowMs / 60_000L) {
        Calendar.getInstance().apply { timeInMillis = nowMs }
    }
    val hour = cal.get(Calendar.HOUR_OF_DAY)
    val isNightHour = if (localSettings.nightStartHour > localSettings.nightEndHour) {
        hour >= localSettings.nightStartHour || hour < localSettings.nightEndHour
    } else {
        hour in localSettings.nightStartHour until localSettings.nightEndHour
    }
    val shouldDim = localSettings.nightDimEnabled &&
        nowMs > wakeBrightUntil &&
        (isNightHour || !isLive || state.sleeping)
    val dimOverlayAlpha by animateFloatAsState(
        targetValue = if (shouldDim) 0.44f else 0f,
        animationSpec = tween(700),
        label = "dim",
    )

    val locale = remember(lang) { if (lang == "en") Locale.ENGLISH else Locale("ru") }
    val timeText = remember(nowMs / 1000L, locale) {
        SimpleDateFormat("HH:mm", locale).format(Date(nowMs))
    }
    val colonVisible = ((nowMs / 1000L) % 2L) == 0L
    val dateText = remember(nowMs / 60_000L, locale) {
        SimpleDateFormat("EEE, d MMM", locale).format(Date(nowMs)).uppercase(locale)
    }

    val effectiveFrame = if (isLive) petFrame ?: cachedSleepFrame else cachedSleepFrame
    val showHudWidget = isLive && localSettings.showSysMonitor && state.sysMonitorEnabled && state.hudRows.isNotEmpty()
    val showMiniPlayer = isLive && state.miniPlayerEnabled && state.activity.hasMediaSession && !state.sleeping && !state.dnd

    fun copyToAndroid(text: String) {
        try {
            val cm = ctx.getSystemService(Context.CLIPBOARD_SERVICE) as? ClipboardManager
            cm?.setPrimaryClip(ClipData.newPlainText("Pixel Pal", text))
        } catch (_: Throwable) {
        }
    }

    Box(
        modifier = Modifier
            .fillMaxSize()
            .background(palette.bg)
            .pointerInput(Unit) {
                detectTapGestures(
                    onTap = {
                        wakeBrightUntil = System.currentTimeMillis() + 15_000L
                    },
                )
            },
    ) {
        BoxWithConstraints(
            modifier = Modifier
                .fillMaxSize()
                .safeDrawingPadding()
                .offset(x = shiftX, y = shiftY)
                .padding(horizontal = 14.dp, vertical = 10.dp),
        ) {
            val screenH = maxHeight
            val isLandscape = maxWidth > maxHeight && maxWidth >= 500.dp
            val hasBubbles = isLive && state.bubbles.isNotEmpty()

            if (isLandscape) {
                // =============================================================
                // LANDSCAPE PIXEL-ART DESK LAYOUT
                // Left half (FIXED weight 1.05f): Full-height Pet — NEVER resizes or shifts!
                // Right half (FIXED weight 1.0f): Bubbles (hiding everything else) OR Clock/HUD/Player/Dock
                // =============================================================
                Row(
                    modifier = Modifier.fillMaxSize(),
                    horizontalArrangement = Arrangement.spacedBy(12.dp),
                    verticalAlignment = Alignment.CenterVertically,
                ) {
                    // Left: Constant-size Pet
                    PetStageCanvas(
                        palette = palette,
                        frame = effectiveFrame,
                        particles = if (isLive) state.particles else emptyList(),
                        petScale = localSettings.petScale,
                        isOffline = !isLive,
                        onTap = {
                            wakeBrightUntil = System.currentTimeMillis() + 15_000L
                            if (isLive) onTapPet()
                        },
                        onShake = {
                            wakeBrightUntil = System.currentTimeMillis() + 15_000L
                            if (isLive) onShakePet()
                        },
                        modifier = Modifier
                            .weight(1.05f)
                            .fillMaxHeight(),
                    )

                    // Right: Either full-area Bubbles OR Clock + Monitor + Mini-Player + Dock
                    if (hasBubbles) {
                        Box(
                            modifier = Modifier
                                .weight(1.0f)
                                .fillMaxHeight(),
                            contentAlignment = Alignment.Center,
                        ) {
                            PixelBubbleStack(
                                palette = palette,
                                lang = lang,
                                bubbles = state.bubbles,
                                tailLeft = true,
                                onClose = onCloseBubble,
                                onCopy = { idx, txt ->
                                    copyToAndroid(txt)
                                    onCopyBubble(idx)
                                },
                                onBodyClick = onClickBubbleBody,
                                onAction = onBubbleAction,
                                modifier = Modifier.fillMaxWidth(),
                            )
                        }
                    } else {
                        Column(
                            modifier = Modifier
                                .weight(1.0f)
                                .fillMaxHeight(),
                            verticalArrangement = Arrangement.SpaceBetween,
                            horizontalAlignment = Alignment.End,
                        ) {
                            Column(
                                modifier = Modifier
                                    .fillMaxWidth()
                                    .weight(1f)
                                    .verticalScroll(rememberScrollState()),
                                verticalArrangement = Arrangement.spacedBy(8.dp),
                                horizontalAlignment = Alignment.End,
                            ) {
                                if (localSettings.showClock || localSettings.showDate) {
                                    PixelClockBlock(
                                        palette = palette,
                                        timeText = timeText,
                                        dateText = dateText,
                                        showClock = localSettings.showClock,
                                        showDate = localSettings.showDate,
                                        colonVisible = colonVisible,
                                        pixelSize = 6.dp,
                                        alignEnd = true,
                                    )
                                }

                                if (!isLive) {
                                    PixelOfflineTag(palette, lang, pcName, onOpenSettings)
                                } else {
                                    PixelStatusTag(palette, lang, state, isStandalone)
                                }

                                if (showHudWidget) {
                                    PixelSysMonitorCard(palette, state.hudRows, modifier = Modifier.fillMaxWidth())
                                }

                                if (showMiniPlayer) {
                                    PixelMiniPlayerCard(
                                        palette = palette,
                                        lang = lang,
                                        title = state.activity.mediaTitle,
                                        artist = state.activity.mediaArtist,
                                        playing = state.activity.mediaPlaying,
                                        bands = state.audioBands,
                                        onPrev = { onMediaControl("prev") },
                                        onPlayPause = { onMediaControl("play_pause") },
                                        onNext = { onMediaControl("next") },
                                        modifier = Modifier.fillMaxWidth(),
                                    )
                                }
                            }

                            Spacer(Modifier.height(6.dp))

                            PixelQuickDock(
                                palette = palette,
                                connected = isLive,
                                dnd = state.dnd,
                                away = state.awayActive,
                                sysMon = state.sysMonitorEnabled,
                                notifCount = state.notifCount,
                                gridMode = true,
                                onHub = onOpenHub,
                                onDnd = onToggleDnd,
                                onAway = onToggleAway,
                                onResetBreak = onResetBreak,
                                onSysMon = onToggleSysMonitor,
                                onSettings = onOpenSettings,
                                modifier = Modifier.fillMaxWidth(),
                            )
                        }
                    }
                }
            } else {
                // =============================================================
                // PORTRAIT PIXEL-ART DESK LAYOUT
                // Pet stays in a FIXED centered Box — NEVER resizes or shifts!
                // When bubbles appear, Clock/HUD/Player/Dock hide so bubbles have clean space on top.
                // =============================================================
                Box(modifier = Modifier.fillMaxSize()) {
                    // Fixed base layer: Pet always identical size & position!
                    PetStageCanvas(
                        palette = palette,
                        frame = effectiveFrame,
                        particles = if (isLive) state.particles else emptyList(),
                        petScale = localSettings.petScale,
                        isOffline = !isLive,
                        onTap = {
                            wakeBrightUntil = System.currentTimeMillis() + 15_000L
                            if (isLive) onTapPet()
                        },
                        onShake = {
                            wakeBrightUntil = System.currentTimeMillis() + 15_000L
                            if (isLive) onShakePet()
                        },
                        modifier = Modifier
                            .align(Alignment.Center)
                            .fillMaxWidth()
                            .height((screenH * 0.48f).coerceAtLeast(200.dp)),
                    )

                    if (hasBubbles) {
                        // Top overlay: Bubbles only (clean, zero clutter, pet untouched!)
                        PixelBubbleStack(
                            palette = palette,
                            lang = lang,
                            bubbles = state.bubbles,
                            tailLeft = false,
                            onClose = onCloseBubble,
                            onCopy = { idx, txt ->
                                copyToAndroid(txt)
                                onCopyBubble(idx)
                            },
                            onBodyClick = onClickBubbleBody,
                            onAction = onBubbleAction,
                            modifier = Modifier
                                .align(Alignment.TopCenter)
                                .fillMaxWidth()
                                .heightIn(max = (screenH * 0.30f).coerceAtLeast(120.dp))
                                .padding(top = 4.dp),
                        )
                    } else {
                        // Top overlay: Clock + Status + Optional PC Monitor
                        Column(
                            modifier = Modifier
                                .align(Alignment.TopCenter)
                                .fillMaxWidth(),
                        ) {
                            Row(
                                modifier = Modifier.fillMaxWidth(),
                                verticalAlignment = Alignment.CenterVertically,
                                horizontalArrangement = Arrangement.SpaceBetween,
                            ) {
                                if (localSettings.showClock || localSettings.showDate) {
                                    PixelClockBlock(
                                        palette = palette,
                                        timeText = timeText,
                                        dateText = dateText,
                                        showClock = localSettings.showClock,
                                        showDate = localSettings.showDate,
                                        colonVisible = colonVisible,
                                        pixelSize = 4.5.dp,
                                        alignEnd = false,
                                    )
                                } else {
                                    Spacer(Modifier.width(1.dp))
                                }

                                if (!isLive) {
                                    PixelOfflineTag(palette, lang, pcName, onOpenSettings)
                                } else {
                                    PixelStatusTag(palette, lang, state, isStandalone)
                                }
                            }

                            if (showHudWidget) {
                                Spacer(Modifier.height(10.dp))
                                PixelSysMonitorCard(palette, state.hudRows, modifier = Modifier.fillMaxWidth())
                            }
                        }

                        // Bottom overlay: Mini-Player + Full-width Dock
                        Column(
                            modifier = Modifier
                                .align(Alignment.BottomCenter)
                                .fillMaxWidth(),
                            verticalArrangement = Arrangement.spacedBy(8.dp),
                        ) {
                            if (showMiniPlayer) {
                                PixelMiniPlayerCard(
                                    palette = palette,
                                    lang = lang,
                                    title = state.activity.mediaTitle,
                                    artist = state.activity.mediaArtist,
                                    playing = state.activity.mediaPlaying,
                                    bands = state.audioBands,
                                    onPrev = { onMediaControl("prev") },
                                    onPlayPause = { onMediaControl("play_pause") },
                                    onNext = { onMediaControl("next") },
                                    modifier = Modifier.fillMaxWidth(),
                                )
                            }

                            PixelQuickDock(
                                palette = palette,
                                connected = isLive,
                                dnd = state.dnd,
                                away = state.awayActive,
                                sysMon = state.sysMonitorEnabled,
                                notifCount = state.notifCount,
                                gridMode = false,
                                onHub = onOpenHub,
                                onDnd = onToggleDnd,
                                onAway = onToggleAway,
                                onResetBreak = onResetBreak,
                                onSysMon = onToggleSysMonitor,
                                onSettings = onOpenSettings,
                                modifier = Modifier.fillMaxWidth(),
                            )
                        }
                    }
                }
            }
        }

        if (dimOverlayAlpha > 0.005f) {
            Box(
                modifier = Modifier
                    .fillMaxSize()
                    .background(Color.Black.copy(alpha = dimOverlayAlpha)),
            )
        }
    }
}

@Composable
private fun PetStageCanvas(
    palette: DisplayPalette,
    frame: ImageBitmap?,
    particles: List<FloatingParticle>,
    petScale: Float,
    isOffline: Boolean,
    onTap: () -> Unit,
    onShake: () -> Unit,
    modifier: Modifier = Modifier,
) {
    var tapBounce by remember { mutableStateOf(false) }
    val scaleAnim by animateFloatAsState(
        targetValue = if (tapBounce) 0.93f else 1.0f,
        animationSpec = tween(100),
        label = "tapScale",
    )
    LaunchedEffect(tapBounce) {
        if (tapBounce) {
            delay(110)
            tapBounce = false
        }
    }

    var shakeAccum by remember { mutableFloatStateOf(0f) }
    var lastShakeSent by remember { mutableLongStateOf(0L) }

    Box(
        modifier = modifier
            .pointerInput(isOffline) {
                detectTapGestures(
                    onTap = {
                        tapBounce = true
                        onTap()
                    },
                )
            }
            .pointerInput(isOffline) {
                detectDragGestures(
                    onDragStart = { shakeAccum = 0f },
                    onDragEnd = { shakeAccum = 0f },
                    onDragCancel = { shakeAccum = 0f },
                    onDrag = { _, dragAmount ->
                        val dx = abs(dragAmount.x)
                        if (dx > 8f) {
                            shakeAccum += dx
                            val now = System.currentTimeMillis()
                            if (shakeAccum > 260f && now - lastShakeSent > 2500L) {
                                shakeAccum = 0f
                                lastShakeSent = now
                                onShake()
                            }
                        }
                    },
                )
            },
        contentAlignment = Alignment.Center,
    ) {
        val glowAlpha = if (palette.isAmoled) 0.18f else if (palette.isDark) 0.13f else 0.08f
        Canvas(
            modifier = Modifier
                .fillMaxSize()
                .scale(scaleAnim),
        ) {
            val glowR = min(size.width, size.height) * 0.46f * petScale.coerceAtMost(1.25f)
            drawCircle(
                brush = Brush.radialGradient(
                    colors = listOf(
                        palette.accent.copy(alpha = if (isOffline) glowAlpha * 0.4f else glowAlpha),
                        Color.Transparent,
                    ),
                    center = Offset(size.width / 2f, size.height * 0.56f),
                    radius = glowR.coerceAtLeast(10f),
                ),
                radius = glowR,
                center = Offset(size.width / 2f, size.height * 0.56f),
            )

            if (frame != null) {
                val baseFit = min(size.width / frame.width.toFloat(), size.height / frame.height.toFloat())
                val drawScale = (baseFit * 0.92f * petScale).coerceAtMost(baseFit * 1.15f)
                val dw = (frame.width * drawScale).roundToInt().coerceAtLeast(1)
                val dh = (frame.height * drawScale).roundToInt().coerceAtLeast(1)
                val dx = ((size.width - dw) / 2f).roundToInt()
                val dy = ((size.height - dh) / 2f).roundToInt()
                drawImage(
                    image = frame,
                    dstOffset = IntOffset(dx, dy),
                    dstSize = IntSize(dw, dh),
                    alpha = if (isOffline) 0.55f else 1.0f,
                    filterQuality = FilterQuality.None,
                )
            }
        }

        particles.forEach { p ->
            val progress = (p.ageMs.toFloat() / 1300f).coerceIn(0f, 1f)
            val alpha = (1f - progress).coerceIn(0f, 1f)
            val riseDp = (-24f - progress * 56f).dp
            val xDp = (p.xOffset * 150f).dp
            Text(
                text = p.sym,
                fontSize = 18.sp,
                fontWeight = FontWeight.Bold,
                fontFamily = FontFamily.Monospace,
                color = parseHexColor(p.colorHex, palette.accent).copy(alpha = alpha),
                modifier = Modifier.offset(x = xDp, y = riseDp),
            )
        }
    }
}

@Composable
private fun PixelClockBlock(
    palette: DisplayPalette,
    timeText: String,
    dateText: String,
    showClock: Boolean,
    showDate: Boolean,
    colonVisible: Boolean,
    pixelSize: androidx.compose.ui.unit.Dp,
    alignEnd: Boolean,
) {
    Column(
        horizontalAlignment = if (alignEnd) Alignment.End else Alignment.Start,
    ) {
        if (showClock) {
            PixelClockCanvas(
                timeText = timeText,
                color = palette.textPrimary,
                shadowColor = palette.border.copy(alpha = 0.35f),
                pixelSize = pixelSize,
                colonVisible = colonVisible,
            )
        }
        if (showDate) {
            Spacer(Modifier.height(3.dp))
            Text(
                text = dateText,
                fontSize = 11.5.sp,
                fontWeight = FontWeight.Bold,
                fontFamily = FontFamily.Monospace,
                letterSpacing = 1.sp,
                color = palette.textMuted,
            )
        }
    }
}

@Composable
private fun PixelStatusTag(
    palette: DisplayPalette,
    lang: String,
    state: RemoteState,
    isStandalone: Boolean,
) {
    val label = when {
        state.dnd -> tr(lang, "НЕ БЕСПОКОИТЬ", "DND")
        state.awayActive -> tr(lang, "ПЕРЕРЫВ", "BREAK")
        state.sleeping -> tr(lang, "СПИТ", "SLEEP")
        state.activity.isInCall -> tr(lang, "СОЗВОН", "CALL")
        state.activity.isTyping -> tr(lang, "ПЕЧАТЬ", "TYPING")
        state.activity.kind == "coding" -> tr(lang, "КОДИНГ", "CODING")
        state.activity.kind == "vibe_coding" -> "VIBE CODE"
        state.activity.isMusic || state.activity.kind == "music" -> tr(lang, "МУЗЫКА", "MUSIC")
        state.activity.isWatching || state.activity.kind == "video" -> tr(lang, "ВИДЕО", "VIDEO")
        state.activity.kind == "gaming" -> tr(lang, "ИГРА", "GAMING")
        state.activity.kind == "chat" -> tr(lang, "ЧАТ", "CHAT")
        state.activity.kind == "reading" -> tr(lang, "ЧТЕНИЕ", "READ")
        else -> state.skinName.uppercase()
    }
    val srcSuffix = if (isStandalone) tr(lang, "ТЕЛ", "PHONE") else tr(lang, "ПК", "PC")
    val dotColor = when {
        state.dnd || state.sleeping -> palette.textMuted
        state.awayActive -> palette.warn
        state.activity.isInCall -> palette.crit
        isStandalone -> palette.border
        else -> palette.good
    }
    PixelCard(
        backgroundColor = palette.surface,
        borderColor = palette.border.copy(alpha = 0.65f),
        borderWidth = 1.5.dp,
        shadowOffset = 2.dp,
        contentPadding = PaddingValues(horizontal = 8.dp, vertical = 4.dp),
    ) {
        Row(verticalAlignment = Alignment.CenterVertically) {
            Box(
                modifier = Modifier
                    .size(7.dp)
                    .background(dotColor),
            )
            Spacer(Modifier.width(6.dp))
            Text(
                text = "$label · $srcSuffix",
                fontSize = 11.sp,
                fontWeight = FontWeight.Bold,
                fontFamily = FontFamily.Monospace,
                color = palette.textPrimary,
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
            )
        }
    }
}

@Composable
private fun PixelOfflineTag(
    palette: DisplayPalette,
    lang: String,
    pcName: String,
    onSettings: () -> Unit,
) {
    PixelCard(
        backgroundColor = palette.surface,
        borderColor = palette.warn,
        borderWidth = 1.5.dp,
        shadowOffset = 2.dp,
        onClick = onSettings,
        contentPadding = PaddingValues(horizontal = 8.dp, vertical = 4.dp),
    ) {
        Row(verticalAlignment = Alignment.CenterVertically) {
            Box(
                modifier = Modifier
                    .size(7.dp)
                    .background(palette.warn),
            )
            Spacer(Modifier.width(6.dp))
            Text(
                text = "${tr(lang, "ЖДУ ПК", "WAIT")}: $pcName",
                fontSize = 11.sp,
                fontWeight = FontWeight.Bold,
                fontFamily = FontFamily.Monospace,
                color = palette.warn,
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
            )
        }
    }
}

@Composable
private fun PixelBubbleStack(
    palette: DisplayPalette,
    lang: String,
    bubbles: List<RemoteBubble>,
    tailLeft: Boolean,
    onClose: (Int) -> Unit,
    onCopy: (Int, String) -> Unit,
    onBodyClick: (Int) -> Unit,
    onAction: (Int, String) -> Unit,
    modifier: Modifier = Modifier,
) {
    Column(
        modifier = modifier.verticalScroll(rememberScrollState()),
        verticalArrangement = Arrangement.spacedBy(8.dp),
    ) {
        bubbles.forEachIndexed { visIdx, b ->
            val isBsod = b.style == "bsod"
            val isAch = b.style == "achievement"
            val isEsc = b.style == "escalated"

            val bg = when {
                isBsod -> Color(0xFF0057D9)
                isAch -> if (palette.isDark) Color(0xFF1F1A0D) else Color(0xFFFFFBEB)
                else -> palette.surface
            }
            val borderCol = when {
                isBsod -> Color(0xFF93C5FD)
                isAch -> Color(0xFFF59E0B)
                isEsc -> palette.crit
                b.accentBorder != null -> parseHexColor(b.accentBorder, palette.border)
                else -> palette.border
            }
            val fgPrimary = if (isBsod) Color.White else palette.textPrimary
            val fgSecondary = if (isBsod) Color(0xFFDBEAFE) else palette.textSecondary

            PixelCard(
                backgroundColor = bg,
                borderColor = borderCol,
                borderWidth = 2.dp,
                shadowOffset = 3.dp,
                tailLeft = tailLeft && visIdx == 0,
                onClick = if (b.clickable) { { onBodyClick(b.index) } } else null,
                contentPadding = PaddingValues(horizontal = 12.dp, vertical = 10.dp),
                modifier = Modifier.fillMaxWidth(),
            ) {
                Column(modifier = Modifier.fillMaxWidth()) {
                    val hasHeader = b.badge.isNotBlank() || b.title.isNotBlank()
                    if (hasHeader) {
                        Row(
                            verticalAlignment = Alignment.CenterVertically,
                            modifier = Modifier.fillMaxWidth(),
                        ) {
                            if (b.badge.isNotBlank()) {
                                Box(
                                    modifier = Modifier
                                        .background(if (isBsod) Color.White.copy(alpha = 0.22f) else borderCol.copy(alpha = 0.18f))
                                        .border(1.dp, borderCol)
                                        .padding(horizontal = 6.dp, vertical = 2.dp),
                                ) {
                                    Text(
                                        text = b.badge.uppercase(),
                                        fontSize = 10.sp,
                                        fontWeight = FontWeight.Bold,
                                        fontFamily = FontFamily.Monospace,
                                        color = if (isBsod) Color.White else if (isEsc) palette.crit else if (isAch) Color(0xFFF59E0B) else borderCol,
                                    )
                                }
                                Spacer(Modifier.width(7.dp))
                            }
                            if (b.title.isNotBlank()) {
                                Text(
                                    text = b.title,
                                    fontSize = 13.sp,
                                    fontWeight = FontWeight.Bold,
                                    fontFamily = FontFamily.Monospace,
                                    color = fgPrimary,
                                    maxLines = 1,
                                    overflow = TextOverflow.Ellipsis,
                                    modifier = Modifier.weight(1f),
                                )
                            } else {
                                Spacer(Modifier.weight(1f))
                            }
                            BubbleMiniButtons(
                                b = b,
                                palette = palette,
                                fgSecondary = fgSecondary,
                                borderCol = borderCol,
                                lang = lang,
                                onCopy = onCopy,
                                onClose = onClose,
                            )
                        }

                        if (b.text.isNotBlank()) {
                            Spacer(Modifier.height(5.dp))
                            Row(verticalAlignment = Alignment.CenterVertically) {
                                if (!b.colorSwatch.isNullOrBlank()) {
                                    Box(
                                        modifier = Modifier
                                            .size(16.dp)
                                            .background(parseHexColor(b.colorSwatch, palette.accent))
                                            .border(1.5.dp, fgPrimary),
                                    )
                                    Spacer(Modifier.width(7.dp))
                                }
                                Text(
                                    text = b.text,
                                    fontSize = 13.5.sp,
                                    fontFamily = FontFamily.Monospace,
                                    color = fgSecondary,
                                    lineHeight = 18.sp,
                                    maxLines = 4,
                                    overflow = TextOverflow.Ellipsis,
                                )
                            }
                        }
                    } else {
                        // Compact single-row pixel speech bubble when badge & title are empty
                        Row(
                            verticalAlignment = Alignment.CenterVertically,
                            modifier = Modifier.fillMaxWidth(),
                        ) {
                            if (!b.colorSwatch.isNullOrBlank()) {
                                Box(
                                    modifier = Modifier
                                        .size(16.dp)
                                        .background(parseHexColor(b.colorSwatch, palette.accent))
                                        .border(1.5.dp, fgPrimary),
                                )
                                Spacer(Modifier.width(7.dp))
                            }
                            Text(
                                text = b.text,
                                fontSize = 14.sp,
                                fontFamily = FontFamily.Monospace,
                                color = fgPrimary,
                                lineHeight = 19.sp,
                                maxLines = 4,
                                overflow = TextOverflow.Ellipsis,
                                modifier = Modifier.weight(1f),
                            )
                            Spacer(Modifier.width(6.dp))
                            BubbleMiniButtons(
                                b = b,
                                palette = palette,
                                fgSecondary = fgSecondary,
                                borderCol = borderCol,
                                lang = lang,
                                onCopy = onCopy,
                                onClose = onClose,
                            )
                        }
                    }

                    if (b.actions.isNotEmpty()) {
                        Spacer(Modifier.height(8.dp))
                        Row(
                            horizontalArrangement = Arrangement.spacedBy(8.dp),
                            modifier = Modifier.fillMaxWidth(),
                        ) {
                            b.actions.forEach { act ->
                                val btnBg = if (act.primary) {
                                    if (isEsc) palette.crit else palette.border
                                } else {
                                    palette.surfaceElevated
                                }
                                val btnTxt = if (act.primary) Color(0xFF070B13) else fgPrimary
                                val btnBdr = if (act.primary) btnBg else borderCol.copy(alpha = 0.7f)
                                PixelButton(
                                    text = act.label,
                                    backgroundColor = btnBg,
                                    borderColor = btnBdr,
                                    textColor = btnTxt,
                                    onClick = { onAction(b.index, act.id) },
                                    modifier = Modifier.weight(1f),
                                )
                            }
                        }
                    }
                }
            }
        }
    }
}

@Composable
private fun BubbleMiniButtons(
    b: RemoteBubble,
    palette: DisplayPalette,
    fgSecondary: Color,
    borderCol: Color,
    lang: String,
    onCopy: (Int, String) -> Unit,
    onClose: (Int) -> Unit,
) {
    Row(horizontalArrangement = Arrangement.spacedBy(6.dp)) {
        if (!b.copyableText.isNullOrBlank()) {
            PixelIconButton(
                icon = if (b.copied) Icons.Rounded.Check else Icons.Rounded.ContentCopy,
                tint = if (b.copied) palette.good else fgSecondary,
                backgroundColor = palette.surfaceElevated,
                borderColor = borderCol.copy(alpha = 0.65f),
                boxSize = 38.dp,
                iconSize = 19.dp,
                contentDescription = tr(lang, "Копировать", "Copy"),
                onClick = { onCopy(b.index, b.copyableText) },
            )
        }
        PixelIconButton(
            icon = Icons.Rounded.Close,
            tint = fgSecondary,
            backgroundColor = palette.surfaceElevated,
            borderColor = borderCol.copy(alpha = 0.65f),
            boxSize = 38.dp,
            iconSize = 20.dp,
            contentDescription = tr(lang, "Закрыть", "Close"),
            onClick = { onClose(b.index) },
        )
    }
}

@Composable
private fun PixelSysMonitorCard(
    palette: DisplayPalette,
    rows: List<HudRow>,
    modifier: Modifier = Modifier,
) {
    PixelCard(
        backgroundColor = palette.surface,
        borderColor = palette.border,
        borderWidth = 2.dp,
        shadowOffset = 3.dp,
        contentPadding = PaddingValues(horizontal = 10.dp, vertical = 8.dp),
        modifier = modifier,
    ) {
        Column(verticalArrangement = Arrangement.spacedBy(5.dp)) {
            rows.forEach { r ->
                val lvlColor = when (r.level) {
                    "crit" -> palette.crit
                    "warn" -> palette.warn
                    "good" -> palette.good
                    else -> palette.ok
                }
                Row(
                    verticalAlignment = Alignment.CenterVertically,
                    modifier = Modifier.fillMaxWidth(),
                ) {
                    Text(
                        text = r.label,
                        fontSize = 10.5.sp,
                        fontWeight = FontWeight.Bold,
                        fontFamily = FontFamily.Monospace,
                        color = palette.textMuted,
                        modifier = Modifier.width(30.dp),
                    )
                    if (r.isBar && r.pct != null) {
                        PixelProgressBar(
                            fraction = r.pct / 100f,
                            fillColor = lvlColor,
                            trackColor = Color(0xFF070B13),
                            borderColor = palette.border.copy(alpha = 0.45f),
                            height = 9.dp,
                            segments = 10,
                            modifier = Modifier.weight(1f),
                        )
                        Spacer(Modifier.width(7.dp))
                    } else {
                        Spacer(Modifier.weight(1f))
                    }
                    Text(
                        text = r.value,
                        fontSize = 11.sp,
                        fontWeight = FontWeight.Bold,
                        fontFamily = FontFamily.Monospace,
                        color = if (r.level == "ok") palette.textPrimary else lvlColor,
                        maxLines = 1,
                    )
                }
            }
        }
    }
}

@Composable
private fun PixelMiniPlayerCard(
    palette: DisplayPalette,
    lang: String,
    title: String,
    artist: String,
    playing: Boolean,
    bands: List<Int>,
    onPrev: () -> Unit,
    onPlayPause: () -> Unit,
    onNext: () -> Unit,
    modifier: Modifier = Modifier,
) {
    PixelCard(
        backgroundColor = palette.surface,
        borderColor = palette.border,
        borderWidth = 2.dp,
        shadowOffset = 3.dp,
        contentPadding = PaddingValues(horizontal = 10.dp, vertical = 9.dp),
        modifier = modifier,
    ) {
        Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
            Row(verticalAlignment = Alignment.CenterVertically) {
                // 5-bar crisp square-pixel beat visualizer
                Row(
                    horizontalArrangement = Arrangement.spacedBy(2.dp),
                    verticalAlignment = Alignment.Bottom,
                    modifier = Modifier.height(22.dp),
                ) {
                    bands.take(5).forEach { level ->
                        val h = (4 + (level.coerceIn(0, 100) * 18) / 100).dp
                        Box(
                            modifier = Modifier
                                .width(4.dp)
                                .height(h)
                                .background(if (playing) palette.border else palette.textMuted.copy(alpha = 0.35f)),
                        )
                    }
                }

                Spacer(Modifier.width(8.dp))

                Column(modifier = Modifier.weight(1f)) {
                    Text(
                        text = title.ifBlank { tr(lang, "МУЗЫКА", "MEDIA") },
                        fontSize = 12.5.sp,
                        fontWeight = FontWeight.Bold,
                        fontFamily = FontFamily.Monospace,
                        color = palette.textPrimary,
                        maxLines = 1,
                        overflow = TextOverflow.Ellipsis,
                    )
                    if (artist.isNotBlank()) {
                        Text(
                            text = artist,
                            fontSize = 11.sp,
                            fontFamily = FontFamily.Monospace,
                            color = palette.textMuted,
                            maxLines = 1,
                            overflow = TextOverflow.Ellipsis,
                        )
                    }
                }
            }

            // Large desk-friendly media control buttons (44-46dp tall, full width)
            Row(
                horizontalArrangement = Arrangement.spacedBy(6.dp),
                modifier = Modifier.fillMaxWidth(),
            ) {
                PixelIconButton(
                    icon = Icons.Rounded.SkipPrevious,
                    tint = palette.textPrimary,
                    backgroundColor = palette.surfaceElevated,
                    borderColor = palette.border.copy(alpha = 0.65f),
                    boxSize = 46.dp,
                    iconSize = 26.dp,
                    fillWidth = true,
                    onClick = onPrev,
                    modifier = Modifier.weight(1f),
                )
                PixelIconButton(
                    icon = if (playing) Icons.Rounded.Pause else Icons.Rounded.PlayArrow,
                    tint = Color(0xFF070B13),
                    backgroundColor = palette.border,
                    borderColor = palette.border,
                    boxSize = 46.dp,
                    iconSize = 28.dp,
                    fillWidth = true,
                    onClick = onPlayPause,
                    modifier = Modifier.weight(1.3f),
                )
                PixelIconButton(
                    icon = Icons.Rounded.SkipNext,
                    tint = palette.textPrimary,
                    backgroundColor = palette.surfaceElevated,
                    borderColor = palette.border.copy(alpha = 0.65f),
                    boxSize = 46.dp,
                    iconSize = 26.dp,
                    fillWidth = true,
                    onClick = onNext,
                    modifier = Modifier.weight(1f),
                )
            }
        }
    }
}

@Composable
private fun PixelQuickDock(
    palette: DisplayPalette,
    connected: Boolean,
    dnd: Boolean,
    away: Boolean,
    sysMon: Boolean,
    notifCount: Int,
    gridMode: Boolean,
    onHub: () -> Unit,
    onDnd: () -> Unit,
    onAway: () -> Unit,
    onResetBreak: () -> Unit,
    onSysMon: () -> Unit,
    onSettings: () -> Unit,
    modifier: Modifier = Modifier,
) {
    PixelCard(
        backgroundColor = palette.surface,
        borderColor = palette.border.copy(alpha = 0.8f),
        borderWidth = 2.dp,
        shadowOffset = 3.dp,
        contentPadding = PaddingValues(6.dp),
        modifier = modifier,
    ) {
        if (!connected) {
            PixelIconButton(
                icon = Icons.Rounded.Tune,
                tint = palette.border,
                backgroundColor = palette.surfaceElevated,
                borderColor = palette.border.copy(alpha = 0.65f),
                boxSize = 48.dp,
                iconSize = 25.dp,
                fillWidth = true,
                onClick = onSettings,
                modifier = Modifier.fillMaxWidth(),
            )
        } else if (gridMode) {
            // 3x2 desk Stream-Deck style large pixel keypad in Landscape (zero clipping, huge tap targets!)
            Column(verticalArrangement = Arrangement.spacedBy(6.dp)) {
                Row(
                    horizontalArrangement = Arrangement.spacedBy(6.dp),
                    modifier = Modifier.fillMaxWidth(),
                ) {
                    PixelIconButton(
                        icon = Icons.Rounded.Inbox,
                        tint = if (notifCount > 0) Color(0xFF070B13) else palette.textSecondary,
                        backgroundColor = if (notifCount > 0) palette.border else palette.surfaceElevated,
                        borderColor = if (notifCount > 0) palette.border else palette.border.copy(alpha = 0.45f),
                        boxSize = 46.dp,
                        iconSize = 24.dp,
                        fillWidth = true,
                        onClick = onHub,
                        modifier = Modifier.weight(1f),
                    )
                    PixelIconButton(
                        icon = Icons.Rounded.DoNotDisturbOn,
                        tint = if (dnd) Color.White else palette.textSecondary,
                        backgroundColor = if (dnd) palette.crit else palette.surfaceElevated,
                        borderColor = if (dnd) palette.crit else palette.border.copy(alpha = 0.45f),
                        boxSize = 46.dp,
                        iconSize = 24.dp,
                        fillWidth = true,
                        onClick = onDnd,
                        modifier = Modifier.weight(1f),
                    )
                    PixelIconButton(
                        icon = Icons.Rounded.Coffee,
                        tint = if (away) Color(0xFF070B13) else palette.textSecondary,
                        backgroundColor = if (away) palette.warn else palette.surfaceElevated,
                        borderColor = if (away) palette.warn else palette.border.copy(alpha = 0.45f),
                        boxSize = 46.dp,
                        iconSize = 24.dp,
                        fillWidth = true,
                        onClick = onAway,
                        modifier = Modifier.weight(1f),
                    )
                }
                Row(
                    horizontalArrangement = Arrangement.spacedBy(6.dp),
                    modifier = Modifier.fillMaxWidth(),
                ) {
                    PixelIconButton(
                        icon = Icons.Rounded.RestartAlt,
                        tint = palette.textSecondary,
                        backgroundColor = palette.surfaceElevated,
                        borderColor = palette.border.copy(alpha = 0.45f),
                        boxSize = 46.dp,
                        iconSize = 24.dp,
                        fillWidth = true,
                        onClick = onResetBreak,
                        modifier = Modifier.weight(1f),
                    )
                    PixelIconButton(
                        icon = Icons.Rounded.MonitorHeart,
                        tint = if (sysMon) Color(0xFF070B13) else palette.textSecondary,
                        backgroundColor = if (sysMon) palette.good else palette.surfaceElevated,
                        borderColor = if (sysMon) palette.good else palette.border.copy(alpha = 0.45f),
                        boxSize = 46.dp,
                        iconSize = 24.dp,
                        fillWidth = true,
                        onClick = onSysMon,
                        modifier = Modifier.weight(1f),
                    )
                    PixelIconButton(
                        icon = Icons.Rounded.Tune,
                        tint = palette.border,
                        backgroundColor = palette.surfaceElevated,
                        borderColor = palette.border.copy(alpha = 0.65f),
                        boxSize = 46.dp,
                        iconSize = 24.dp,
                        fillWidth = true,
                        onClick = onSettings,
                        modifier = Modifier.weight(1f),
                    )
                }
            }
        } else {
            // Full-width 6-button 48dp tall bar in Portrait
            Row(
                horizontalArrangement = Arrangement.spacedBy(6.dp),
                verticalAlignment = Alignment.CenterVertically,
                modifier = Modifier.fillMaxWidth(),
            ) {
                PixelIconButton(
                    icon = Icons.Rounded.Inbox,
                    tint = if (notifCount > 0) Color(0xFF070B13) else palette.textSecondary,
                    backgroundColor = if (notifCount > 0) palette.border else palette.surfaceElevated,
                    borderColor = if (notifCount > 0) palette.border else palette.border.copy(alpha = 0.45f),
                    boxSize = 48.dp,
                    iconSize = 24.dp,
                    fillWidth = true,
                    onClick = onHub,
                    modifier = Modifier.weight(1f),
                )
                PixelIconButton(
                    icon = Icons.Rounded.DoNotDisturbOn,
                    tint = if (dnd) Color.White else palette.textSecondary,
                    backgroundColor = if (dnd) palette.crit else palette.surfaceElevated,
                    borderColor = if (dnd) palette.crit else palette.border.copy(alpha = 0.45f),
                    boxSize = 48.dp,
                    iconSize = 24.dp,
                    fillWidth = true,
                    onClick = onDnd,
                    modifier = Modifier.weight(1f),
                )
                PixelIconButton(
                    icon = Icons.Rounded.Coffee,
                    tint = if (away) Color(0xFF070B13) else palette.textSecondary,
                    backgroundColor = if (away) palette.warn else palette.surfaceElevated,
                    borderColor = if (away) palette.warn else palette.border.copy(alpha = 0.45f),
                    boxSize = 48.dp,
                    iconSize = 24.dp,
                    fillWidth = true,
                    onClick = onAway,
                    modifier = Modifier.weight(1f),
                )
                PixelIconButton(
                    icon = Icons.Rounded.RestartAlt,
                    tint = palette.textSecondary,
                    backgroundColor = palette.surfaceElevated,
                    borderColor = palette.border.copy(alpha = 0.45f),
                    boxSize = 48.dp,
                    iconSize = 24.dp,
                    fillWidth = true,
                    onClick = onResetBreak,
                    modifier = Modifier.weight(1f),
                )
                PixelIconButton(
                    icon = Icons.Rounded.MonitorHeart,
                    tint = if (sysMon) Color(0xFF070B13) else palette.textSecondary,
                    backgroundColor = if (sysMon) palette.good else palette.surfaceElevated,
                    borderColor = if (sysMon) palette.good else palette.border.copy(alpha = 0.45f),
                    boxSize = 48.dp,
                    iconSize = 24.dp,
                    fillWidth = true,
                    onClick = onSysMon,
                    modifier = Modifier.weight(1f),
                )
                PixelIconButton(
                    icon = Icons.Rounded.Tune,
                    tint = palette.border,
                    backgroundColor = palette.surfaceElevated,
                    borderColor = palette.border.copy(alpha = 0.65f),
                    boxSize = 48.dp,
                    iconSize = 24.dp,
                    fillWidth = true,
                    onClick = onSettings,
                    modifier = Modifier.weight(1f),
                )
            }
        }
    }
}
