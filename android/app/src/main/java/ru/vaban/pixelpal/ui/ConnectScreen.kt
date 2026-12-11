package ru.vaban.pixelpal.ui

import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.imePadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.safeDrawingPadding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.rounded.Computer
import androidx.compose.material.icons.rounded.ExpandLess
import androidx.compose.material.icons.rounded.ExpandMore
import androidx.compose.material.icons.rounded.QrCodeScanner
import androidx.compose.material.icons.rounded.Wifi
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.Icon
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.RectangleShape
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import ru.vaban.pixelpal.model.ConnectionStatus
import ru.vaban.pixelpal.model.DiscoveredPc
import ru.vaban.pixelpal.ui.theme.DisplayPalette

@Composable
fun ConnectScreen(
    palette: DisplayPalette,
    lang: String,
    discoveredPcs: List<DiscoveredPc>,
    status: ConnectionStatus,
    statusMessage: String?,
    onScanQr: () -> Unit,
    onStartStandalone: () -> Unit,
    onPair: (hosts: List<String>, port: Int, pin: String, pcName: String) -> Unit,
) {
    var selectedPc by remember { mutableStateOf<DiscoveredPc?>(null) }
    var dialogPin by remember { mutableStateOf("") }

    var manualExpanded by remember { mutableStateOf(false) }
    var manualHost by remember { mutableStateOf("") }
    var manualPort by remember { mutableStateOf("47831") }
    var manualPin by remember { mutableStateOf("") }

    val isBusy = status == ConnectionStatus.CONNECTING

    Box(
        modifier = Modifier
            .fillMaxSize()
            .background(palette.bg)
            .safeDrawingPadding()
            .imePadding(),
        contentAlignment = Alignment.TopCenter,
    ) {
        Column(
            modifier = Modifier
                .widthIn(max = 540.dp)
                .fillMaxSize()
                .verticalScroll(rememberScrollState())
                .padding(horizontal = 18.dp, vertical = 20.dp),
            horizontalAlignment = Alignment.CenterHorizontally,
        ) {
            Spacer(Modifier.height(6.dp))

            PixelCard(
                backgroundColor = palette.surface,
                borderColor = palette.border,
                borderWidth = 2.dp,
                shadowOffset = 3.dp,
                contentPadding = PaddingValues(12.dp),
            ) {
                Icon(
                    imageVector = Icons.Rounded.Computer,
                    contentDescription = null,
                    tint = palette.border,
                    modifier = Modifier.size(30.dp),
                )
            }
            Spacer(Modifier.height(12.dp))
            Text(
                text = "PIXEL PAL DISPLAY",
                fontSize = 20.sp,
                fontWeight = FontWeight.Bold,
                fontFamily = FontFamily.Monospace,
                letterSpacing = 1.5.sp,
                color = palette.textPrimary,
            )
            Spacer(Modifier.height(4.dp))
            Text(
                text = tr(
                    lang,
                    "На ПК: Настройки → Внешний экран (Android)",
                    "On PC: Settings → External Display (Android)",
                ),
                fontSize = 12.sp,
                fontFamily = FontFamily.Monospace,
                color = palette.textMuted,
                textAlign = TextAlign.Center,
            )

            if (isBusy || !statusMessage.isNullOrBlank()) {
                Spacer(Modifier.height(14.dp))
                val isErr = !isBusy && !statusMessage.isNullOrBlank()
                val errText = when (statusMessage) {
                    "invalid_credentials" -> tr(lang, "Неверный 6-значный код или устройство было отвязано.", "Invalid 6-digit PIN or device was unpaired.")
                    "unpaired" -> tr(lang, "Устройство отвязано на ПК. Подключитесь заново.", "Unpaired on PC. Please pair again.")
                    "replaced" -> tr(lang, "Подключилось другое устройство.", "Replaced by another device.")
                    "invalid_qr" -> tr(lang, "QR-код не от Pixel Pal.", "Not a valid Pixel Pal QR code.")
                    else -> statusMessage ?: tr(lang, "Подключение…", "Connecting…")
                }
                PixelCard(
                    backgroundColor = palette.surface,
                    borderColor = if (isErr) palette.crit else palette.border,
                    borderWidth = 2.dp,
                    shadowOffset = 3.dp,
                    modifier = Modifier.fillMaxWidth(),
                ) {
                    Row(verticalAlignment = Alignment.CenterVertically) {
                        if (isBusy) {
                            CircularProgressIndicator(
                                modifier = Modifier.size(16.dp),
                                strokeWidth = 2.dp,
                                color = palette.border,
                            )
                            Spacer(Modifier.width(10.dp))
                            Text(
                                text = tr(lang, "ПОДКЛЮЧАЮСЬ К ПК…", "CONNECTING TO PC…"),
                                fontSize = 12.sp,
                                fontWeight = FontWeight.Bold,
                                fontFamily = FontFamily.Monospace,
                                color = palette.textPrimary,
                            )
                        } else {
                            Text(
                                text = errText,
                                fontSize = 12.sp,
                                fontFamily = FontFamily.Monospace,
                                color = palette.crit,
                            )
                        }
                    }
                }
            }

            Spacer(Modifier.height(16.dp))

            // Primary QR Scan CTA in crisp pixel style
            PixelCard(
                backgroundColor = palette.border,
                borderColor = palette.textPrimary,
                borderWidth = 2.dp,
                shadowOffset = 3.dp,
                onClick = if (!isBusy) onScanQr else null,
                contentPadding = PaddingValues(vertical = 13.dp, horizontal = 16.dp),
                modifier = Modifier.fillMaxWidth(),
            ) {
                Row(
                    verticalAlignment = Alignment.CenterVertically,
                    horizontalArrangement = Arrangement.Center,
                    modifier = Modifier.fillMaxWidth(),
                ) {
                    Icon(
                        Icons.Rounded.QrCodeScanner,
                        contentDescription = null,
                        tint = Color(0xFF070B13),
                        modifier = Modifier.size(20.dp),
                    )
                    Spacer(Modifier.width(10.dp))
                    Text(
                        text = tr(lang, "СКАНИРОВАТЬ QR С ПК", "SCAN QR CODE ON PC"),
                        fontSize = 13.5.sp,
                        fontWeight = FontWeight.Bold,
                        fontFamily = FontFamily.Monospace,
                        color = Color(0xFF070B13),
                    )
                }
            }

            Spacer(Modifier.height(10.dp))

            // Standalone mode CTA (works completely without a PC!)
            PixelButton(
                text = tr(lang, "РАБОТАТЬ БЕЗ ПК (АВТОНОМНО)", "RUN STANDALONE (NO PC)"),
                backgroundColor = palette.surface,
                borderColor = palette.border,
                textColor = palette.textPrimary,
                fontSizeSp = 13,
                minHeight = 46.dp,
                enabled = !isBusy,
                onClick = onStartStandalone,
                modifier = Modifier.fillMaxWidth(),
            )

            Spacer(Modifier.height(14.dp))

            // Discovered PCs card
            PixelCard(
                backgroundColor = palette.surface,
                borderColor = palette.border,
                borderWidth = 2.dp,
                shadowOffset = 3.dp,
                contentPadding = PaddingValues(14.dp),
                modifier = Modifier.fillMaxWidth(),
            ) {
                Column(modifier = Modifier.fillMaxWidth()) {
                    Row(
                        verticalAlignment = Alignment.CenterVertically,
                        modifier = Modifier.fillMaxWidth(),
                    ) {
                        Icon(
                            imageVector = Icons.Rounded.Wifi,
                            contentDescription = null,
                            tint = palette.border,
                            modifier = Modifier.size(17.dp),
                        )
                        Spacer(Modifier.width(8.dp))
                        Text(
                            text = tr(lang, "КОМПЬЮТЕРЫ В WI-FI", "PCS ON LOCAL WI-FI"),
                            fontSize = 13.sp,
                            fontWeight = FontWeight.Bold,
                            fontFamily = FontFamily.Monospace,
                            color = palette.textPrimary,
                            modifier = Modifier.weight(1f),
                        )
                        CircularProgressIndicator(
                            modifier = Modifier.size(13.dp),
                            strokeWidth = 2.dp,
                            color = palette.textMuted,
                        )
                    }

                    Spacer(Modifier.height(10.dp))

                    if (discoveredPcs.isEmpty()) {
                        Text(
                            text = tr(
                                lang,
                                "Ищу ПК с запущенным Pixel Pal в той же Wi-Fi сети…",
                                "Searching for a PC running Pixel Pal on the same Wi-Fi…",
                            ),
                            fontSize = 12.sp,
                            fontFamily = FontFamily.Monospace,
                            color = palette.textMuted,
                        )
                    } else {
                        Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
                            discoveredPcs.forEach { pc ->
                                Box(
                                    modifier = Modifier
                                        .fillMaxWidth()
                                        .background(palette.surfaceElevated)
                                        .border(1.5.dp, palette.border.copy(alpha = 0.7f))
                                        .clickable(enabled = !isBusy) {
                                            dialogPin = ""
                                            selectedPc = pc
                                        }
                                        .padding(horizontal = 12.dp, vertical = 10.dp),
                                ) {
                                    Row(verticalAlignment = Alignment.CenterVertically) {
                                        Box(
                                            modifier = Modifier
                                                .size(9.dp)
                                                .background(palette.good),
                                        )
                                        Spacer(Modifier.width(10.dp))
                                        Column(modifier = Modifier.weight(1f)) {
                                            Text(
                                                text = pc.pcName,
                                                fontSize = 14.sp,
                                                fontWeight = FontWeight.Bold,
                                                fontFamily = FontFamily.Monospace,
                                                color = palette.textPrimary,
                                            )
                                            Text(
                                                text = "${pc.host}:${pc.port} · ${pc.skinName}",
                                                fontSize = 11.5.sp,
                                                fontFamily = FontFamily.Monospace,
                                                color = palette.textMuted,
                                            )
                                        }
                                        Text(
                                            text = tr(lang, "[ВЫБРАТЬ]", "[PAIR]"),
                                            fontSize = 12.sp,
                                            fontWeight = FontWeight.Bold,
                                            fontFamily = FontFamily.Monospace,
                                            color = palette.border,
                                        )
                                    }
                                }
                            }
                        }
                    }
                }
            }

            Spacer(Modifier.height(12.dp))

            // Manual IP fallback
            PixelCard(
                backgroundColor = palette.surface,
                borderColor = palette.border.copy(alpha = 0.65f),
                borderWidth = 1.5.dp,
                shadowOffset = 3.dp,
                contentPadding = PaddingValues(14.dp),
                modifier = Modifier.fillMaxWidth(),
            ) {
                Column(modifier = Modifier.fillMaxWidth()) {
                    Row(
                        verticalAlignment = Alignment.CenterVertically,
                        modifier = Modifier
                            .fillMaxWidth()
                            .clickable { manualExpanded = !manualExpanded },
                    ) {
                        Text(
                            text = tr(lang, "ПОДКЛЮЧИТЬСЯ ВРУЧНУЮ (IP)", "MANUAL CONNECTION (IP)"),
                            fontSize = 12.5.sp,
                            fontWeight = FontWeight.Bold,
                            fontFamily = FontFamily.Monospace,
                            color = palette.textSecondary,
                            modifier = Modifier.weight(1f),
                        )
                        Icon(
                            imageVector = if (manualExpanded) Icons.Rounded.ExpandLess else Icons.Rounded.ExpandMore,
                            contentDescription = null,
                            tint = palette.textMuted,
                        )
                    }

                    if (manualExpanded) {
                        Spacer(Modifier.height(10.dp))
                        Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                            OutlinedTextField(
                                value = manualHost,
                                onValueChange = { manualHost = it },
                                label = { Text("IP (192.168.x.x)", fontFamily = FontFamily.Monospace, fontSize = 12.sp) },
                                singleLine = true,
                                shape = RectangleShape,
                                modifier = Modifier.weight(1.7f),
                            )
                            OutlinedTextField(
                                value = manualPort,
                                onValueChange = { manualPort = it.filter { c -> c.isDigit() }.take(5) },
                                label = { Text(tr(lang, "ПОРТ", "PORT"), fontFamily = FontFamily.Monospace, fontSize = 12.sp) },
                                singleLine = true,
                                shape = RectangleShape,
                                keyboardOptions = KeyboardOptions(keyboardType = KeyboardType.Number),
                                modifier = Modifier.weight(1f),
                            )
                        }
                        Spacer(Modifier.height(8.dp))
                        OutlinedTextField(
                            value = manualPin,
                            onValueChange = { manualPin = it.filter { c -> c.isDigit() }.take(6) },
                            label = { Text(tr(lang, "6-ЗНАЧНЫЙ КОД С ПК", "6-DIGIT PIN"), fontFamily = FontFamily.Monospace, fontSize = 12.sp) },
                            singleLine = true,
                            shape = RectangleShape,
                            keyboardOptions = KeyboardOptions(keyboardType = KeyboardType.Number),
                            modifier = Modifier.fillMaxWidth(),
                        )
                        Spacer(Modifier.height(10.dp))
                        PixelButton(
                            text = tr(lang, "ПОДКЛЮЧИТЬСЯ", "CONNECT"),
                            backgroundColor = palette.border,
                            borderColor = palette.border,
                            textColor = Color(0xFF070B13),
                            enabled = !isBusy && manualHost.isNotBlank() && manualPin.length == 6,
                            onClick = {
                                val h = manualHost.trim()
                                val p = manualPort.toIntOrNull() ?: 47831
                                if (h.isNotEmpty() && manualPin.length == 6) {
                                    onPair(listOf(h), p, manualPin, h)
                                }
                            },
                            modifier = Modifier.fillMaxWidth(),
                        )
                    }
                }
            }
            Spacer(Modifier.height(24.dp))
        }
    }

    val pcForPin = selectedPc
    if (pcForPin != null) {
        AlertDialog(
            onDismissRequest = { selectedPc = null },
            shape = RectangleShape,
            containerColor = palette.surface,
            titleContentColor = palette.textPrimary,
            textContentColor = palette.textSecondary,
            title = {
                Text(
                    text = pcForPin.pcName,
                    fontWeight = FontWeight.Bold,
                    fontFamily = FontFamily.Monospace,
                    color = palette.border,
                )
            },
            text = {
                Column {
                    Text(
                        text = tr(
                            lang,
                            "Введите 6-значный код из настроек Pixel Pal на ПК:",
                            "Enter the 6-digit pairing PIN from Pixel Pal settings on PC:",
                        ),
                        fontSize = 12.sp,
                        fontFamily = FontFamily.Monospace,
                    )
                    Spacer(Modifier.height(10.dp))
                    OutlinedTextField(
                        value = dialogPin,
                        onValueChange = { dialogPin = it.filter { c -> c.isDigit() }.take(6) },
                        label = { Text("PIN", fontFamily = FontFamily.Monospace) },
                        singleLine = true,
                        shape = RectangleShape,
                        keyboardOptions = KeyboardOptions(keyboardType = KeyboardType.Number),
                        modifier = Modifier.fillMaxWidth(),
                    )
                }
            },
            confirmButton = {
                PixelButton(
                    text = tr(lang, "ПОДКЛЮЧИТЬ", "PAIR"),
                    backgroundColor = palette.border,
                    borderColor = palette.border,
                    textColor = Color(0xFF070B13),
                    enabled = dialogPin.length == 6,
                    onClick = {
                        val pin = dialogPin
                        selectedPc = null
                        onPair(listOf(pcForPin.host), pcForPin.port, pin, pcForPin.pcName)
                    },
                )
            },
            dismissButton = {
                PixelButton(
                    text = tr(lang, "ОТМЕНА", "CANCEL"),
                    backgroundColor = palette.surfaceElevated,
                    borderColor = palette.border.copy(alpha = 0.5f),
                    textColor = palette.textSecondary,
                    onClick = { selectedPc = null },
                )
            },
        )
    }
}
