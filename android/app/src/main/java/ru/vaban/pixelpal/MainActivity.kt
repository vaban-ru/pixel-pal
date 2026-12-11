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
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.collectLatest
import kotlinx.coroutines.launch
import ru.vaban.pixelpal.data.DisplayPrefs
import ru.vaban.pixelpal.engine.SkinRepository
import ru.vaban.pixelpal.local.LocalCompanionEngine
import ru.vaban.pixelpal.local.PhoneBridge
import ru.vaban.pixelpal.model.ConnectionStatus
import ru.vaban.pixelpal.model.OrientationMode
import ru.vaban.pixelpal.model.SourceMode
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
    private lateinit var skinRepo: SkinRepository
    private lateinit var localEngine: LocalCompanionEngine
    private lateinit var client: PixelPalClient

    private val notifAccessFlow = MutableStateFlow(false)
    private val settingsSyncFlow = MutableStateFlow<Pair<String, String?>?>(null)

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        enableEdgeToEdge()

        prefs = DisplayPrefs(this)
        skinRepo = SkinRepository(this)
        localEngine = LocalCompanionEngine(applicationContext, skinRepo)
        notifAccessFlow.value = PhoneBridge.isNotificationAccessEnabled(this)

        client = PixelPalClient(
            prefs = prefs,
            onSkinSynced = { skinId, skinJson, acc ->
                val compiled = skinRepo.saveSyncedPcSkin(skinJson)
                if (compiled != null) {
                    val builtins = setOf("clawd", "robo-cube", "clippy", "cyber-octopus", "friendly-ghost")
                    val localId = if (builtins.contains(skinId)) skinId else "pc_synced"
                    settingsSyncFlow.value = localId to (acc ?: "none")
                }
            },
        )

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

        // Auto-connect to saved PC if previously paired
        val hasInitiallySavedPc = client.connectSaved()

        setContent {
            val status by client.status.collectAsState()
            val statusMessage by client.statusMessage.collectAsState()
            val pcName by client.pcName.collectAsState()
            val pcRemoteState by client.remoteState.collectAsState()
            val pcRemoteHub by client.remoteHub.collectAsState()
            val pcPetFrame by client.petFrame.collectAsState()
            val cachedSleepFrame by client.cachedSleepFrame.collectAsState()
            val offlineSinceMs by client.offlineSinceMs.collectAsState()
            val discoveredPcs by LanDiscovery.pcs.collectAsState()

            val localState by localEngine.state.collectAsState()
            val localHub by localEngine.hub.collectAsState()
            val localFrame by localEngine.frame.collectAsState()
            val notifAccessEnabled by notifAccessFlow.collectAsState()
            val syncedSkinPair by settingsSyncFlow.collectAsState()

            var localSettings by remember { mutableStateOf(prefs.loadDisplaySettings()) }
            var forceConnectScreen by remember { mutableStateOf(!hasInitiallySavedPc && !localSettings.standaloneActive) }
            var showHub by remember { mutableStateOf(false) }
            var showSettings by remember { mutableStateOf(false) }
            var qrError by remember { mutableStateOf<String?>(null) }
            var availableSkins by remember { mutableStateOf(skinRepo.listAvailableSkins()) }

            // Grace delay timer before seamlessly handing over from offline PC to autonomous Phone mode
            var pcOfflineGraceElapsed by remember { mutableStateOf(!hasInitiallySavedPc) }

            LaunchedEffect(status, localSettings.sourceMode) {
                if (status == ConnectionStatus.CONNECTED) {
                    pcOfflineGraceElapsed = false
                    forceConnectScreen = false
                } else if (localSettings.sourceMode == SourceMode.AUTO) {
                    if (prefs.loadSavedPc() == null) {
                        pcOfflineGraceElapsed = true
                    } else {
                        delay(4500L)
                        if (client.status.value != ConnectionStatus.CONNECTED) {
                            pcOfflineGraceElapsed = true
                        }
                    }
                } else {
                    pcOfflineGraceElapsed = false
                }
            }

            // Persist synced skin & accessory from PC automatically so standalone matches PC 1-to-1!
            LaunchedEffect(syncedSkinPair) {
                val pair = syncedSkinPair ?: return@LaunchedEffect
                val (newSkinId, newAcc) = pair
                val updated = localSettings.copy(
                    localSkinId = newSkinId,
                    localAccessory = newAcc ?: "none",
                )
                localSettings = updated
                prefs.saveDisplaySettings(updated)
                availableSkins = skinRepo.listAvailableSkins()
            }

            val hasSavedPc = prefs.loadSavedPc() != null
            val isPcConnected = status == ConnectionStatus.CONNECTED

            val isDisplayMode = !forceConnectScreen && (
                isPcConnected ||
                    status == ConnectionStatus.RECONNECTING ||
                    localSettings.standaloneActive ||
                    localSettings.sourceMode == SourceMode.PHONE_ONLY
                )

            val usingLocal = isDisplayMode && when (localSettings.sourceMode) {
                SourceMode.PHONE_ONLY -> true
                SourceMode.PC_ONLY -> false
                SourceMode.AUTO -> !isPcConnected && (!hasSavedPc || pcOfflineGraceElapsed || localSettings.standaloneActive)
            }

            // Configure and start/stop autonomous LocalCompanionEngine smoothly
            LaunchedEffect(
                usingLocal,
                localSettings.localSkinId,
                localSettings.localAccessory,
                localSettings.localSysMonitorEnabled,
                localSettings.localSoundEnabled,
                pcRemoteState.lang,
            ) {
                val langToUse = if (hasSavedPc) pcRemoteState.lang else defaultAppLang()
                localEngine.configure(
                    skinId = localSettings.localSkinId,
                    accessory = localSettings.localAccessory,
                    langCode = langToUse,
                    sysMonitorOn = localSettings.localSysMonitorEnabled,
                    soundOn = localSettings.localSoundEnabled,
                )
                if (usingLocal) {
                    localEngine.start()
                } else {
                    localEngine.stop()
                }
            }

            val activeState = if (usingLocal) localState else pcRemoteState
            val activeHub = if (usingLocal) localHub else pcRemoteHub
            val activeFrame = if (usingLocal) localFrame else pcPetFrame
            val effectiveLang = if (isDisplayMode) activeState.lang else defaultAppLang()

            val palette = remember(localSettings.bgMode, activeState.pcDarkTheme, activeState.skinAccent) {
                buildDisplayPalette(
                    bgMode = localSettings.bgMode,
                    pcDarkTheme = activeState.pcDarkTheme,
                    skinAccentHex = activeState.skinAccent,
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
            LaunchedEffect(isDisplayMode, usingLocal, status, localSettings.offlineDimMinutes, offlineSinceMs) {
                applyImmersiveMode(isDisplayMode)
                if (!isDisplayMode) {
                    setKeepScreenOn(false)
                } else if (usingLocal || status == ConnectionStatus.CONNECTED || localSettings.offlineDimMinutes <= 0) {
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
                        isStandalone = usingLocal,
                        pcName = pcName,
                        state = activeState,
                        petFrame = activeFrame,
                        cachedSleepFrame = cachedSleepFrame,
                        localSettings = localSettings,
                        onTapPet = { if (usingLocal) localEngine.tapPet() else client.tapPet() },
                        onShakePet = { if (usingLocal) localEngine.shakePet() else client.shakePet() },
                        onCloseBubble = { if (usingLocal) localEngine.closeBubble(it) else client.closeBubble(it) },
                        onCopyBubble = { if (usingLocal) localEngine.copyBubble(it) else client.copyBubble(it) },
                        onClickBubbleBody = { if (usingLocal) localEngine.clickBubbleBody(it) else client.clickBubbleBody(it) },
                        onBubbleAction = { idx, id ->
                            if (usingLocal) localEngine.triggerBubbleAction(idx, id) else client.triggerBubbleAction(idx, id)
                        },
                        onMediaControl = { if (usingLocal) localEngine.mediaControl(it) else client.mediaControl(it) },
                        onToggleDnd = { if (usingLocal) localEngine.toggleDnd() else client.toggleDnd() },
                        onToggleAway = { if (usingLocal) localEngine.toggleAway() else client.toggleAway() },
                        onResetBreak = { if (usingLocal) localEngine.resetBreak() else client.resetBreak() },
                        onToggleSysMonitor = {
                            if (usingLocal) {
                                val next = localEngine.toggleSysMonitor()
                                val updated = localSettings.copy(localSysMonitorEnabled = next)
                                localSettings = updated
                                prefs.saveDisplaySettings(updated)
                            } else {
                                client.toggleSysMonitor()
                            }
                        },
                        onOpenHub = {
                            if (!usingLocal) client.requestHub()
                            showHub = true
                        },
                        onOpenSettings = {
                            notifAccessFlow.value = PhoneBridge.isNotificationAccessEnabled(this@MainActivity)
                            availableSkins = skinRepo.listAvailableSkins()
                            showSettings = true
                        },
                    )

                    if (showHub) {
                        HubBottomSheet(
                            palette = palette,
                            lang = effectiveLang,
                            hub = activeHub,
                            onDismiss = { showHub = false },
                            onClearTab = { if (usingLocal) localEngine.clearHub(it) else client.clearHub(it) },
                            onClickNotif = { if (usingLocal) localEngine.clickHubNotif(it) else client.clickHubNotif(it) },
                            onCopyNotif = { if (usingLocal) localEngine.copyHubNotif(it) else client.copyHubNotif(it) },
                            onCopyClip = { if (usingLocal) localEngine.copyHubClip(it) else client.copyHubClip(it) },
                        )
                    }

                    if (showSettings) {
                        DisplaySettingsSheet(
                            palette = palette,
                            lang = effectiveLang,
                            pcName = pcName,
                            hasSavedPc = hasSavedPc,
                            pcConnected = isPcConnected,
                            isStandalone = usingLocal,
                            notifAccessEnabled = notifAccessEnabled,
                            availableSkins = availableSkins,
                            settings = localSettings,
                            onUpdate = { updated ->
                                localSettings = updated
                                prefs.saveDisplaySettings(updated)
                                localEngine.setSkin(updated.localSkinId)
                                localEngine.setAccessory(updated.localAccessory)
                            },
                            onOpenNotifSettings = {
                                PhoneBridge.openNotificationAccessSettings(this@MainActivity)
                            },
                            onReconnect = { client.connectSaved() },
                            onPairPc = {
                                showHub = false
                                showSettings = false
                                client.disconnect(clearSaved = true)
                                val updated = localSettings.copy(standaloneActive = false)
                                localSettings = updated
                                prefs.saveDisplaySettings(updated)
                                forceConnectScreen = true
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
                        onStartStandalone = {
                            qrError = null
                            val updated = localSettings.copy(standaloneActive = true)
                            localSettings = updated
                            prefs.saveDisplaySettings(updated)
                            forceConnectScreen = false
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

    override fun onResume() {
        super.onResume()
        notifAccessFlow.value = PhoneBridge.isNotificationAccessEnabled(this)
    }

    override fun onDestroy() {
        localEngine.stop()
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
