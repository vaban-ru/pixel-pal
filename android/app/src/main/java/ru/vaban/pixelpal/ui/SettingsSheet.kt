package ru.vaban.pixelpal.ui

import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.displayCutout
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.navigationBarsPadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.statusBars
import androidx.compose.foundation.layout.union
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.windowInsetsPadding
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.rounded.Close
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.ModalBottomSheet
import androidx.compose.material3.Text
import androidx.compose.material3.rememberModalBottomSheetState
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.RectangleShape
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import ru.vaban.pixelpal.engine.SkinMeta
import ru.vaban.pixelpal.model.DisplayBgMode
import ru.vaban.pixelpal.model.LocalDisplaySettings
import ru.vaban.pixelpal.model.OrientationMode
import ru.vaban.pixelpal.model.SourceMode
import ru.vaban.pixelpal.ui.theme.DisplayPalette
import kotlin.math.roundToInt

@OptIn(ExperimentalMaterial3Api::class, ExperimentalLayoutApi::class)
@Composable
fun DisplaySettingsSheet(
    palette: DisplayPalette,
    lang: String,
    pcName: String,
    hasSavedPc: Boolean,
    pcConnected: Boolean,
    isStandalone: Boolean,
    notifAccessEnabled: Boolean,
    availableSkins: List<SkinMeta>,
    settings: LocalDisplaySettings,
    onUpdate: (LocalDisplaySettings) -> Unit,
    onOpenNotifSettings: () -> Unit,
    onReconnect: () -> Unit,
    onPairPc: () -> Unit,
    onDismiss: () -> Unit,
) {
    val sheetState = rememberModalBottomSheetState(skipPartiallyExpanded = true)

    ModalBottomSheet(
        onDismissRequest = onDismiss,
        sheetState = sheetState,
        modifier = Modifier.windowInsetsPadding(WindowInsets.statusBars.union(WindowInsets.displayCutout)),
        shape = RectangleShape,
        containerColor = palette.surface,
        contentColor = palette.textPrimary,
        dragHandle = {
            Box(
                modifier = Modifier
                    .fillMaxWidth()
                    .height(3.dp)
                    .background(palette.border),
            )
        },
    ) {
        Column(
            modifier = Modifier
                .fillMaxWidth()
                .verticalScroll(rememberScrollState())
                .padding(horizontal = 16.dp, vertical = 12.dp)
                .navigationBarsPadding()
                .padding(bottom = 18.dp),
            verticalArrangement = Arrangement.spacedBy(12.dp),
        ) {
            Row(
                verticalAlignment = Alignment.CenterVertically,
                modifier = Modifier.fillMaxWidth(),
            ) {
                Text(
                    text = tr(lang, "НАСТРОЙКИ ЭКРАНА", "DISPLAY SETTINGS"),
                    fontSize = 16.sp,
                    fontWeight = FontWeight.Bold,
                    fontFamily = FontFamily.Monospace,
                    letterSpacing = 1.sp,
                    color = palette.border,
                    modifier = Modifier.weight(1f),
                )
                PixelIconButton(
                    icon = Icons.Rounded.Close,
                    tint = palette.textPrimary,
                    backgroundColor = palette.surfaceElevated,
                    borderColor = palette.border.copy(alpha = 0.65f),
                    boxSize = 40.dp,
                    iconSize = 20.dp,
                    contentDescription = tr(lang, "Закрыть", "Close"),
                    onClick = onDismiss,
                )
            }

            // Data Source Mode (Auto Hybrid / PC Only / Phone Standalone)
            SectionLabel(palette, tr(lang, "ИСТОЧНИК ДАННЫХ", "DATA SOURCE"))
            val srcOptions = listOf(
                SourceMode.AUTO to tr(lang, "АВТО", "AUTO"),
                SourceMode.PC_ONLY to tr(lang, "ТОЛЬКО ПК", "PC ONLY"),
                SourceMode.PHONE_ONLY to tr(lang, "ТЕЛЕФОН", "PHONE"),
            )
            PixelSegmentRow(
                palette = palette,
                options = srcOptions,
                selected = settings.sourceMode,
                onSelect = { onUpdate(settings.copy(sourceMode = it)) },
            )
            Text(
                text = when (settings.sourceMode) {
                    SourceMode.AUTO -> tr(
                        lang,
                        "При подключённом ПК показывает ПК, при отключении — сам переходит на данные телефона.",
                        "Shows PC when online; seamlessly switches to standalone phone mode when offline.",
                    )
                    SourceMode.PC_ONLY -> tr(
                        lang,
                        "Ждёт только ПК, не переключается на автономный режим телефона.",
                        "PC display only; waits for PC without switching to phone data.",
                    )
                    SourceMode.PHONE_ONLY -> tr(
                        lang,
                        "Всегда работает автономно от телефона (даже если ПК в сети).",
                        "Always runs standalone using phone data (ignores PC).",
                    )
                },
                fontSize = 11.sp,
                fontFamily = FontFamily.Monospace,
                color = palette.textMuted,
            )

            // Notification & Media access permission card (for standalone mode)
            SectionLabel(palette, tr(lang, "УВЕДОМЛЕНИЯ И МУЗЫКА ТЕЛЕФОНА", "PHONE NOTIFICATIONS & MEDIA"))
            PixelCard(
                backgroundColor = palette.surfaceElevated,
                borderColor = if (notifAccessEnabled) palette.good else palette.warn,
                borderWidth = 1.5.dp,
                shadowOffset = 2.dp,
                modifier = Modifier.fillMaxWidth(),
            ) {
                Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
                    Row(verticalAlignment = Alignment.CenterVertically) {
                        Text(
                            text = tr(lang, "Доступ к уведомлениям", "Notification access"),
                            fontSize = 13.sp,
                            fontWeight = FontWeight.Bold,
                            fontFamily = FontFamily.Monospace,
                            color = palette.textPrimary,
                            modifier = Modifier.weight(1f),
                        )
                        Text(
                            text = if (notifAccessEnabled) "ON" else "OFF",
                            fontSize = 12.sp,
                            fontWeight = FontWeight.Bold,
                            fontFamily = FontFamily.Monospace,
                            color = if (notifAccessEnabled) palette.good else palette.warn,
                        )
                    }
                    Text(
                        text = tr(
                            lang,
                            "Нужен, чтобы в автономном режиме показывать уведомления телефона и управлять музыкой.",
                            "Required in standalone mode to show phone notifications and control phone music.",
                        ),
                        fontSize = 11.sp,
                        fontFamily = FontFamily.Monospace,
                        color = palette.textMuted,
                    )
                    PixelButton(
                        text = if (notifAccessEnabled) {
                            tr(lang, "НАСТРОЙКИ ДОСТУПА ANDROID", "ANDROID ACCESS SETTINGS")
                        } else {
                            tr(lang, "ВЫДАТЬ ДОСТУП К УВЕДОМЛЕНИЯМ", "GRANT NOTIFICATION ACCESS")
                        },
                        backgroundColor = if (notifAccessEnabled) palette.surface else palette.warn,
                        borderColor = if (notifAccessEnabled) palette.border else palette.warn,
                        textColor = if (notifAccessEnabled) palette.textPrimary else Color(0xFF070B13),
                        onClick = onOpenNotifSettings,
                        modifier = Modifier.fillMaxWidth(),
                    )
                }
            }

            // Autonomous Skin & Accessory selector
            SectionLabel(palette, tr(lang, "СКИН В АВТОНОМНОМ РЕЖИМЕ", "STANDALONE SKIN"))
            FlowRow(
                horizontalArrangement = Arrangement.spacedBy(6.dp),
                verticalArrangement = Arrangement.spacedBy(6.dp),
                modifier = Modifier.fillMaxWidth(),
            ) {
                availableSkins.forEach { skin ->
                    val sel = settings.localSkinId == skin.id
                    Box(
                        contentAlignment = Alignment.Center,
                        modifier = Modifier
                            .height(40.dp)
                            .background(if (sel) palette.border else palette.surfaceElevated)
                            .border(2.dp, if (sel) palette.border else palette.border.copy(alpha = 0.45f))
                            .clickable { onUpdate(settings.copy(localSkinId = skin.id)) }
                            .padding(horizontal = 12.dp),
                    ) {
                        Text(
                            text = skin.name.uppercase(),
                            fontSize = 11.5.sp,
                            fontWeight = FontWeight.Bold,
                            fontFamily = FontFamily.Monospace,
                            color = if (sel) Color(0xFF070B13) else palette.textSecondary,
                        )
                    }
                }
            }

            SectionLabel(palette, tr(lang, "АКСЕССУАР (АВТОНОМНО)", "ACCESSORY (STANDALONE)"))
            val accList = listOf(
                "none" to tr(lang, "НЕТ", "NONE"),
                "halo" to tr(lang, "НИМБ", "HALO"),
                "crown" to tr(lang, "КОРОНА", "CROWN"),
                "top_hat" to tr(lang, "ЦИЛИНДР", "TOP HAT"),
                "night_cap" to tr(lang, "КОЛПАК", "CAP"),
                "gold_headphones" to tr(lang, "ЗОЛ.НАУШН.", "GOLD HP"),
                "deal_glasses" to tr(lang, "ОЧКИ", "SHADES"),
            )
            FlowRow(
                horizontalArrangement = Arrangement.spacedBy(6.dp),
                verticalArrangement = Arrangement.spacedBy(6.dp),
                modifier = Modifier.fillMaxWidth(),
            ) {
                accList.forEach { (id, label) ->
                    val sel = settings.localAccessory == id
                    Box(
                        contentAlignment = Alignment.Center,
                        modifier = Modifier
                            .height(38.dp)
                            .background(if (sel) palette.border else palette.surfaceElevated)
                            .border(2.dp, if (sel) palette.border else palette.border.copy(alpha = 0.45f))
                            .clickable { onUpdate(settings.copy(localAccessory = id)) }
                            .padding(horizontal = 10.dp),
                    ) {
                        Text(
                            text = label,
                            fontSize = 11.sp,
                            fontWeight = FontWeight.Bold,
                            fontFamily = FontFamily.Monospace,
                            color = if (sel) Color(0xFF070B13) else palette.textSecondary,
                        )
                    }
                }
            }

            PixelToggleRow(
                palette,
                tr(lang, "Звуки в автономном режиме", "Standalone 8-bit sounds"),
                tr(lang, "Чиптюн-звуки кликов, уведомлений и батареи", "Chiptune clicks, alerts and battery sounds"),
                settings.localSoundEnabled,
            ) { onUpdate(settings.copy(localSoundEnabled = it)) }

            // Background theme
            SectionLabel(palette, tr(lang, "ФОН И ТЕМА", "BACKGROUND & THEME"))
            val bgOptions = listOf(
                DisplayBgMode.AMOLED to "AMOLED",
                DisplayBgMode.GRAPHITE to tr(lang, "ГРАФИТ", "DARK"),
                DisplayBgMode.LIGHT to tr(lang, "СВЕТЛАЯ", "LIGHT"),
                DisplayBgMode.FOLLOW_PC to tr(lang, "КАК ПК", "PC"),
            )
            PixelSegmentRow(
                palette = palette,
                options = bgOptions,
                selected = settings.bgMode,
                onSelect = { onUpdate(settings.copy(bgMode = it)) },
            )

            SectionLabel(
                palette,
                "${tr(lang, "РАЗМЕР ПИТОМЦА", "PET SCALE")}: ${(settings.petScale * 100).roundToInt()}%",
            )
            Row(
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.spacedBy(8.dp),
                modifier = Modifier.fillMaxWidth(),
            ) {
                PixelButton(
                    text = "−",
                    backgroundColor = palette.surfaceElevated,
                    borderColor = palette.border,
                    textColor = palette.textPrimary,
                    fontSizeSp = 18,
                    minHeight = 44.dp,
                    enabled = settings.petScale > 0.71f,
                    onClick = {
                        val next = ((settings.petScale * 10f).roundToInt() - 1).coerceIn(7, 15) / 10f
                        onUpdate(settings.copy(petScale = next))
                    },
                    modifier = Modifier.width(56.dp),
                )
                PixelProgressBar(
                    fraction = ((settings.petScale - 0.7f) / 0.8f).coerceIn(0f, 1f),
                    fillColor = palette.border,
                    trackColor = Color(0xFF070B13),
                    borderColor = palette.border.copy(alpha = 0.6f),
                    height = 18.dp,
                    segments = 8,
                    modifier = Modifier.weight(1f),
                )
                PixelButton(
                    text = "+",
                    backgroundColor = palette.surfaceElevated,
                    borderColor = palette.border,
                    textColor = palette.textPrimary,
                    fontSizeSp = 18,
                    minHeight = 44.dp,
                    enabled = settings.petScale < 1.49f,
                    onClick = {
                        val next = ((settings.petScale * 10f).roundToInt() + 1).coerceIn(7, 15) / 10f
                        onUpdate(settings.copy(petScale = next))
                    },
                    modifier = Modifier.width(56.dp),
                )
            }

            SectionLabel(palette, tr(lang, "ВИДЖЕТЫ", "WIDGETS"))
            PixelToggleRow(
                palette,
                tr(lang, "Пиксельные часы", "Pixel clock"),
                tr(lang, "Крупные 5×7 часы на экране", "Large 5×7 bitmap clock"),
                settings.showClock,
            ) { onUpdate(settings.copy(showClock = it)) }

            PixelToggleRow(
                palette,
                tr(lang, "Дата", "Date"),
                tr(lang, "День недели и число под часами", "Weekday and date under clock"),
                settings.showDate,
            ) { onUpdate(settings.copy(showDate = it)) }

            PixelToggleRow(
                palette,
                tr(lang, "Системный монитор", "System Monitor widget"),
                tr(lang, "Метрики ПК или RAM/батарея/диск телефона", "PC metrics or phone RAM/battery/storage"),
                settings.showSysMonitor,
            ) { onUpdate(settings.copy(showSysMonitor = it)) }

            SectionLabel(palette, tr(lang, "ЗАЩИТА ЭКРАНА И СОН", "SCREEN PROTECTION & SLEEP"))
            PixelToggleRow(
                palette,
                tr(lang, "Защита от выгорания (AMOLED)", "Burn-in protection (AMOLED)"),
                tr(lang, "Микро-сдвиг элементов раз в минуту", "Gentle micro-shift every minute"),
                settings.burnInProtection,
            ) { onUpdate(settings.copy(burnInProtection = it)) }

            PixelToggleRow(
                palette,
                tr(lang, "Ночное затемнение", "Night dimming"),
                tr(lang, "Приглушать ночью (23:00–07:00) и при сне", "Dim at night (23:00–07:00) & sleep"),
                settings.nightDimEnabled,
            ) { onUpdate(settings.copy(nightDimEnabled = it)) }

            SectionLabel(palette, tr(lang, "ГАСИТЬ ЭКРАН БЕЗ ПК (ТОЛЬКО ПК)", "SCREEN OFF WHEN OFFLINE"))
            val timeoutOpts = listOf(
                0 to tr(lang, "НИКОГДА", "NEVER"),
                5 to "5M",
                15 to "15M",
                30 to "30M",
            )
            PixelSegmentRow(
                palette = palette,
                options = timeoutOpts,
                selected = settings.offlineDimMinutes,
                onSelect = { onUpdate(settings.copy(offlineDimMinutes = it)) },
            )

            SectionLabel(palette, tr(lang, "ОРИЕНТАЦИЯ ЭКРАНА", "ORIENTATION"))
            val orientOpts = listOf(
                OrientationMode.AUTO to tr(lang, "АВТО", "AUTO"),
                OrientationMode.LANDSCAPE to tr(lang, "АЛЬБОМ", "LAND"),
                OrientationMode.PORTRAIT to tr(lang, "ПОРТРЕТ", "PORT"),
            )
            PixelSegmentRow(
                palette = palette,
                options = orientOpts,
                selected = settings.orientationMode,
                onSelect = { onUpdate(settings.copy(orientationMode = it)) },
            )

            SectionLabel(palette, tr(lang, "СВЯЗЬ С ПК", "PC CONNECTION"))
            PixelCard(
                backgroundColor = palette.surfaceElevated,
                borderColor = palette.border.copy(alpha = 0.7f),
                borderWidth = 1.5.dp,
                shadowOffset = 2.dp,
                modifier = Modifier.fillMaxWidth(),
            ) {
                Column {
                    Row(verticalAlignment = Alignment.CenterVertically) {
                        Text(
                            text = if (hasSavedPc) pcName else tr(lang, "ПК не привязан", "No PC paired"),
                            fontSize = 14.sp,
                            fontWeight = FontWeight.Bold,
                            fontFamily = FontFamily.Monospace,
                            color = palette.textPrimary,
                            modifier = Modifier.weight(1f),
                        )
                        val stText = when {
                            pcConnected -> "PC ONLINE"
                            isStandalone -> tr(lang, "ТЕЛЕФОН", "PHONE")
                            else -> "OFFLINE"
                        }
                        val stCol = when {
                            pcConnected -> palette.good
                            isStandalone -> palette.border
                            else -> palette.warn
                        }
                        Text(
                            text = stText,
                            fontSize = 11.sp,
                            fontWeight = FontWeight.Bold,
                            fontFamily = FontFamily.Monospace,
                            color = stCol,
                        )
                    }
                    Spacer(Modifier.height(10.dp))
                    if (hasSavedPc) {
                        Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                            PixelButton(
                                text = tr(lang, "ПЕРЕПОДКЛ.", "RECONNECT"),
                                backgroundColor = palette.surface,
                                borderColor = palette.border,
                                textColor = palette.textPrimary,
                                onClick = {
                                    onReconnect()
                                    onDismiss()
                                },
                                modifier = Modifier.weight(1f),
                            )
                            PixelButton(
                                text = tr(lang, "СМЕНИТЬ ПК", "SWITCH PC"),
                                backgroundColor = palette.surface,
                                borderColor = palette.crit,
                                textColor = palette.crit,
                                onClick = {
                                    onPairPc()
                                    onDismiss()
                                },
                                modifier = Modifier.weight(1f),
                            )
                        }
                    } else {
                        PixelButton(
                            text = tr(lang, "ПРИВЯЗАТЬ ПК (QR / WI-FI)", "PAIR PC (QR / WI-FI)"),
                            backgroundColor = palette.border,
                            borderColor = palette.border,
                            textColor = Color(0xFF070B13),
                            onClick = {
                                onPairPc()
                                onDismiss()
                            },
                            modifier = Modifier.fillMaxWidth(),
                        )
                    }
                }
            }
        }
    }
}

@Composable
private fun SectionLabel(palette: DisplayPalette, text: String) {
    Text(
        text = text,
        fontSize = 11.sp,
        fontWeight = FontWeight.Bold,
        fontFamily = FontFamily.Monospace,
        letterSpacing = 0.8.sp,
        color = palette.border,
    )
}

@Composable
private fun <T> PixelSegmentRow(
    palette: DisplayPalette,
    options: List<Pair<T, String>>,
    selected: T,
    onSelect: (T) -> Unit,
) {
    Row(
        horizontalArrangement = Arrangement.spacedBy(6.dp),
        modifier = Modifier.fillMaxWidth(),
    ) {
        options.forEach { (value, label) ->
            val sel = value == selected
            Box(
                contentAlignment = Alignment.Center,
                modifier = Modifier
                    .weight(1f)
                    .height(44.dp)
                    .background(if (sel) palette.border else palette.surfaceElevated)
                    .border(2.dp, if (sel) palette.border else palette.border.copy(alpha = 0.45f))
                    .clickable { onSelect(value) }
                    .padding(horizontal = 4.dp),
            ) {
                Text(
                    text = label,
                    fontSize = 12.sp,
                    fontWeight = FontWeight.Bold,
                    fontFamily = FontFamily.Monospace,
                    color = if (sel) Color(0xFF070B13) else palette.textSecondary,
                    maxLines = 1,
                    overflow = TextOverflow.Ellipsis,
                )
            }
        }
    }
}

@Composable
private fun PixelToggleRow(
    palette: DisplayPalette,
    title: String,
    subtitle: String,
    checked: Boolean,
    onCheckedChange: (Boolean) -> Unit,
) {
    Row(
        verticalAlignment = Alignment.CenterVertically,
        modifier = Modifier
            .fillMaxWidth()
            .background(palette.surfaceElevated)
            .border(1.5.dp, palette.border.copy(alpha = 0.4f))
            .clickable { onCheckedChange(!checked) }
            .padding(horizontal = 12.dp, vertical = 12.dp),
    ) {
        Column(modifier = Modifier.weight(1f)) {
            Text(
                text = title,
                fontSize = 13.5.sp,
                fontWeight = FontWeight.Bold,
                fontFamily = FontFamily.Monospace,
                color = palette.textPrimary,
            )
            Text(
                text = subtitle,
                fontSize = 11.5.sp,
                fontFamily = FontFamily.Monospace,
                color = palette.textMuted,
            )
        }
        Spacer(Modifier.width(12.dp))
        Box(
            contentAlignment = Alignment.Center,
            modifier = Modifier
                .width(62.dp)
                .height(34.dp)
                .background(if (checked) palette.border else palette.surface)
                .border(2.dp, if (checked) palette.border else palette.textMuted),
        ) {
            Text(
                text = if (checked) "ON" else "OFF",
                fontSize = 12.sp,
                fontWeight = FontWeight.Bold,
                fontFamily = FontFamily.Monospace,
                color = if (checked) Color(0xFF070B13) else palette.textMuted,
            )
        }
    }
}
