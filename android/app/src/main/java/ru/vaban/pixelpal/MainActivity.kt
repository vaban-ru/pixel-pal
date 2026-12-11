package ru.vaban.pixelpal

import android.content.pm.ActivityInfo
import android.os.Bundle
import android.view.WindowManager
import androidx.activity.ComponentActivity
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.compose.setContent
import androidx.activity.enableEdgeToEdge
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.core.view.WindowCompat
import androidx.core.view.WindowInsetsCompat
import androidx.core.view.WindowInsetsControllerCompat
import androidx.lifecycle.lifecycleScope
import com.journeyapps.barcodescanner.ScanContract
import com.journeyapps.barcodescanner.ScanOptions
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.collectLatest
import kotlinx.coroutines.launch
import ru.vaban.pixelpal.data.DisplayPrefs
import ru.vaban.pixelpal.model.ConnectionStatus
import ru.vaban.pixelpal.model.OrientationMode
import ru.vaban.pixelpal.net.LanDiscovery
import ru.vaban.pixelpal.net.PixelPalClient
import ru.vaban.pixelpal.ui.ConnectScreen
import ru.vaban.pixelpal.ui.DisplayScreen
import ru.vaban.pixelpal.ui.DisplaySettingsSheet
import ru.vaban.pixelpal.ui.HubBottomSheet
import ru.vaban.pixelpal.ui.defaultAppLang
import ru.vaban.pixelpal.ui.tr
import ru.vaban.pixelpal.ui.theme.PixelPalTheme
import ru.vaban.pixelpal.ui.theme.buildDisplayPalette

class MainActivity : ComponentActivity() {
    private lateinit var prefs: DisplayPrefs
    private lateinit var client: PixelPalClient

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        enableEdgeToEdge()

        prefs = DisplayPrefs(this)
        client = PixelPalClient(prefs)

        // Start LAN discovery & nudge reconnect when paired PC returns online
        LanDiscovery.start(this, lifecycleScope)
        lifecycleScope.launch {
            LanDiscovery.pcs.collectLatest { list ->
                val saved = prefs.loadSavedPc() ?: return@collectLatest
                val match = list.firstOrNull {
                    it.pcName.equals(saved.pcName, ignoreCase = true) || saved.hosts.contains(it.host)
                }
                if (match != null) {
                    client.nudgeReconnectIfMatching(match.host, match.port)
                }
            }
        }

        // Auto-connect if previously paired
        client.connectSaved()

        setContent {
            val status by client.status.collectAsState()
            val statusMessage by client.statusMessage.collectAsState()
            val pcName by client.pcName.collectAsState()
            val remoteState by client.remoteState.collectAsState()
            val remoteHub by client.remoteHub.collectAsState()
            val petFrame by client.petFrame.collectAsState()
            val cachedSleepFrame by client.cachedSleepFrame.collectAsState()
            val offlineSinceMs by client.offlineSinceMs.collectAsState()
            val discoveredPcs by LanDiscovery.pcs.collectAsState()

            var localSettings by remember { mutableStateOf(prefs.loadDisplaySettings()) }
            var showHub by remember { mutableStateOf(false) }
            var showSettings by remember { mutableStateOf(false) }
            var qrError by remember { mutableStateOf<String?>(null) }

            val isDisplayMode = status == ConnectionStatus.CONNECTED || status == ConnectionStatus.RECONNECTING
            val effectiveLang = if (isDisplayMode) remoteState.lang else defaultAppLang()

            val palette = remember(localSettings.bgMode, remoteState.pcDarkTheme, remoteState.skinAccent) {
                buildDisplayPalette(
                    bgMode = localSettings.bgMode,
                    pcDarkTheme = remoteState.pcDarkTheme,
                    skinAccentHex = remoteState.skinAccent,
                )
            }

            // Apply orientation lock
            LaunchedEffect(localSettings.orientationMode, isDisplayMode) {
                requestedOrientation = if (!isDisplayMode) {
                    ActivityInfo.SCREEN_ORIENTATION_UNSPECIFIED
                } else {
                    when (localSettings.orientationMode) {
                        OrientationMode.LANDSCAPE -> ActivityInfo.SCREEN_ORIENTATION_SENSOR_LANDSCAPE
                        OrientationMode.PORTRAIT -> ActivityInfo.SCREEN_ORIENTATION_SENSOR_PORTRAIT
                        OrientationMode.AUTO -> ActivityInfo.SCREEN_ORIENTATION_UNSPECIFIED
                    }
                }
            }

            // Apply immersive kiosk fullscreen & keep-screen-on policy
            LaunchedEffect(isDisplayMode, status, localSettings.offlineDimMinutes, offlineSinceMs) {
                applyImmersiveMode(isDisplayMode)
                if (!isDisplayMode) {
                    setKeepScreenOn(false)
                } else if (status == ConnectionStatus.CONNECTED || localSettings.offlineDimMinutes <= 0) {
                    setKeepScreenOn(true)
                } else {
                    val since = offlineSinceMs ?: System.currentTimeMillis()
                    val timeoutMs = localSettings.offlineDimMinutes * 60_000L
                    val remaining = timeoutMs - (System.currentTimeMillis() - since)
                    if (remaining <= 0L) {
                        setKeepScreenOn(false)
                    } else {
                        setKeepScreenOn(true)
                        delay(remaining)
                        setKeepScreenOn(false)
                    }
                }
            }

            // QR scanner launcher
            val qrLauncher = rememberLauncherForActivityResult(ScanContract()) { result ->
                val raw = result.contents ?: return@rememberLauncherForActivityResult
                val parsed = LanDiscovery.parseQrUri(raw)
                if (parsed != null) {
                    qrError = null
                    val lanMatch = discoveredPcs.firstOrNull {
                        it.pcName.equals(parsed.pcName, ignoreCase = true)
                    }
                    val mergedHosts = buildList {
                        if (lanMatch != null) add(lanMatch.host)
                        addAll(parsed.hosts)
                    }.distinct().sortedBy { host ->
                        when {
                            lanMatch != null && host == lanMatch.host -> 0
                            host.startsWith("192.168.") -> 1
                            host.startsWith("10.") -> 2
                            else -> 3
                        }
                    }
                    client.pairWithPin(mergedHosts, parsed.port, parsed.pin, parsed.pcName)
                } else {
                    qrError = "invalid_qr"
                }
            }

            PixelPalTheme(palette = palette) {
                if (isDisplayMode) {
                    DisplayScreen(
                        palette = palette,
                        status = status,
                        pcName = pcName,
                        state = remoteState,
                        petFrame = petFrame,
                        cachedSleepFrame = cachedSleepFrame,
                        localSettings = localSettings,
                        onTapPet = { client.tapPet() },
                        onShakePet = { client.shakePet() },
                        onCloseBubble = { client.closeBubble(it) },
                        onCopyBubble = { client.copyBubble(it) },
                        onClickBubbleBody = { client.clickBubbleBody(it) },
                        onBubbleAction = { idx, id -> client.triggerBubbleAction(idx, id) },
                        onMediaControl = { client.mediaControl(it) },
                        onToggleDnd = { client.toggleDnd() },
                        onToggleAway = { client.toggleAway() },
                        onResetBreak = { client.resetBreak() },
                        onToggleSysMonitor = { client.toggleSysMonitor() },
                        onOpenHub = {
                            client.requestHub()
                            showHub = true
                        },
                        onOpenSettings = { showSettings = true },
                    )

                    if (showHub) {
                        HubBottomSheet(
                            palette = palette,
                            lang = effectiveLang,
                            hub = remoteHub,
                            onDismiss = { showHub = false },
                            onClearTab = { client.clearHub(it) },
                            onClickNotif = { client.clickHubNotif(it) },
                            onCopyNotif = { client.copyHubNotif(it) },
                            onCopyClip = { client.copyHubClip(it) },
                        )
                    }

                    if (showSettings) {
                        DisplaySettingsSheet(
                            palette = palette,
                            lang = effectiveLang,
                            pcName = pcName,
                            connected = status == ConnectionStatus.CONNECTED,
                            settings = localSettings,
                            onUpdate = { updated ->
                                localSettings = updated
                                prefs.saveDisplaySettings(updated)
                            },
                            onReconnect = { client.connectSaved() },
                            onUnpair = {
                                showHub = false
                                showSettings = false
                                client.disconnect(clearSaved = true)
                            },
                            onDismiss = { showSettings = false },
                        )
                    }
                } else {
                    ConnectScreen(
                        palette = palette,
                        lang = effectiveLang,
                        discoveredPcs = discoveredPcs,
                        status = status,
                        statusMessage = qrError ?: statusMessage,
                        onScanQr = {
                            qrError = null
                            val opts = ScanOptions().apply {
                                setDesiredBarcodeFormats(ScanOptions.QR_CODE)
                                setPrompt(
                                    tr(
                                        effectiveLang,
                                        "Наведите камеру на QR-код в настройках Pixel Pal на ПК",
                                        "Point camera at the QR code in Pixel Pal PC Settings",
                                    ),
                                )
                                setBeepEnabled(false)
                                setOrientationLocked(false)
                            }
                            qrLauncher.launch(opts)
                        },
                        onPair = { hosts, port, pin, name ->
                            qrError = null
                            client.pairWithPin(hosts, port, pin, name)
                        },
                    )
                }
            }
        }
    }

    override fun onDestroy() {
        LanDiscovery.stop()
        client.disconnect(clearSaved = false)
        super.onDestroy()
    }

    private fun setKeepScreenOn(on: Boolean) {
        if (on) {
            window.addFlags(WindowManager.LayoutParams.FLAG_KEEP_SCREEN_ON)
        } else {
            window.clearFlags(WindowManager.LayoutParams.FLAG_KEEP_SCREEN_ON)
        }
    }

    private fun applyImmersiveMode(immersive: Boolean) {
        val controller = WindowCompat.getInsetsController(window, window.decorView)
        if (immersive) {
            controller.systemBarsBehavior =
                WindowInsetsControllerCompat.BEHAVIOR_SHOW_TRANSIENT_BARS_BY_SWIPE
            controller.hide(WindowInsetsCompat.Type.systemBars())
        } else {
            controller.show(WindowInsetsCompat.Type.systemBars())
        }
    }
}
