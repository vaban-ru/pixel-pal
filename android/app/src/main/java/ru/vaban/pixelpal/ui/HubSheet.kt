package ru.vaban.pixelpal.ui

import android.content.ClipData
import android.content.ClipboardManager
import android.content.Context
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.displayCutout
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.navigationBarsPadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.statusBars
import androidx.compose.foundation.layout.union
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.windowInsetsPadding
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.rounded.OpenInNew
import androidx.compose.material.icons.rounded.Check
import androidx.compose.material.icons.rounded.Close
import androidx.compose.material.icons.rounded.ContentCopy
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.Icon
import androidx.compose.material3.ModalBottomSheet
import androidx.compose.material3.Text
import androidx.compose.material3.rememberModalBottomSheetState
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.RectangleShape
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import ru.vaban.pixelpal.model.RemoteHub
import ru.vaban.pixelpal.ui.theme.DisplayPalette

@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun HubBottomSheet(
    palette: DisplayPalette,
    lang: String,
    hub: RemoteHub,
    onDismiss: () -> Unit,
    onClearTab: (String) -> Unit,
    onClickNotif: (Int) -> Unit,
    onCopyNotif: (Int) -> Unit,
    onCopyClip: (Int) -> Unit,
) {
    val sheetState = rememberModalBottomSheetState(skipPartiallyExpanded = true)
    var tab by remember { mutableIntStateOf(0) }
    val ctx = LocalContext.current

    fun copyToAndroidClipboard(text: String) {
        try {
            val cm = ctx.getSystemService(Context.CLIPBOARD_SERVICE) as? ClipboardManager
            cm?.setPrimaryClip(ClipData.newPlainText("Pixel Pal", text))
        } catch (_: Throwable) {
        }
    }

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
                .padding(horizontal = 16.dp, vertical = 12.dp)
                .navigationBarsPadding()
                .padding(bottom = 16.dp),
        ) {
            Row(
                verticalAlignment = Alignment.CenterVertically,
                modifier = Modifier.fillMaxWidth(),
            ) {
                Text(
                    text = "PIXEL HUB",
                    fontSize = 16.sp,
                    fontWeight = FontWeight.Bold,
                    fontFamily = FontFamily.Monospace,
                    letterSpacing = 1.sp,
                    color = palette.border,
                    modifier = Modifier.weight(1f),
                )
                if ((tab == 0 && hub.notifs.isNotEmpty()) || (tab == 1 && hub.clips.isNotEmpty())) {
                    PixelButton(
                        text = tr(lang, "ОЧИСТИТЬ", "CLEAR"),
                        backgroundColor = palette.surfaceElevated,
                        borderColor = palette.crit,
                        textColor = palette.crit,
                        fontSizeSp = 12,
                        minHeight = 40.dp,
                        contentPadding = PaddingValues(horizontal = 12.dp, vertical = 6.dp),
                        onClick = { onClearTab(if (tab == 0) "notifs" else "clip") },
                    )
                    Spacer(Modifier.width(8.dp))
                }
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

            Spacer(Modifier.height(10.dp))

            val tabs = listOf(
                if (hub.notifs.isEmpty()) tr(lang, "УВЕДЫ", "ALERTS") else "${tr(lang, "УВЕДЫ", "ALERTS")}(${hub.notifs.size})",
                if (hub.clips.isEmpty()) tr(lang, "БУФЕР", "CLIP") else "${tr(lang, "БУФЕР", "CLIP")}(${hub.clips.size})",
                tr(lang, "ДЕНЬ", "STATS"),
                tr(lang, "ПЕЧАТЬ", "TYPE"),
            )
            Row(
                horizontalArrangement = Arrangement.spacedBy(6.dp),
                modifier = Modifier.fillMaxWidth(),
            ) {
                tabs.forEachIndexed { idx, label ->
                    val sel = tab == idx
                    Box(
                        contentAlignment = Alignment.Center,
                        modifier = Modifier
                            .weight(1f)
                            .height(44.dp)
                            .background(if (sel) palette.border else palette.surfaceElevated)
                            .border(2.dp, if (sel) palette.border else palette.border.copy(alpha = 0.45f))
                            .clickable { tab = idx }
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

            Spacer(Modifier.height(12.dp))

            Box(
                modifier = Modifier
                    .fillMaxWidth()
                    .heightIn(min = 220.dp, max = 420.dp),
            ) {
                when (tab) {
                    0 -> {
                        if (hub.notifs.isEmpty()) {
                            EmptyHubPlaceholder(palette, tr(lang, "Уведомлений пока нет", "No notifications yet"))
                        } else {
                            LazyColumn(verticalArrangement = Arrangement.spacedBy(8.dp)) {
                                items(hub.notifs, key = { "${it.index}-${it.timeStr}-${it.title}" }) { n ->
                                    PixelCard(
                                        backgroundColor = palette.surfaceElevated,
                                        borderColor = palette.border.copy(alpha = 0.65f),
                                        borderWidth = 1.5.dp,
                                        shadowOffset = 2.dp,
                                        onClick = {
                                            onClickNotif(n.index)
                                            onDismiss()
                                        },
                                        modifier = Modifier.fillMaxWidth(),
                                    ) {
                                        Row(verticalAlignment = Alignment.CenterVertically) {
                                            Column(modifier = Modifier.weight(1f)) {
                                                Row(verticalAlignment = Alignment.CenterVertically) {
                                                    Text(
                                                        text = n.appName.ifBlank { "WINDOWS" }.uppercase(),
                                                        fontSize = 10.5.sp,
                                                        fontWeight = FontWeight.Bold,
                                                        fontFamily = FontFamily.Monospace,
                                                        color = palette.border,
                                                    )
                                                    Spacer(Modifier.width(8.dp))
                                                    Text(
                                                        text = n.timeStr,
                                                        fontSize = 10.5.sp,
                                                        fontFamily = FontFamily.Monospace,
                                                        color = palette.textMuted,
                                                    )
                                                }
                                                if (n.title.isNotBlank()) {
                                                    Text(
                                                        text = n.title,
                                                        fontSize = 12.5.sp,
                                                        fontWeight = FontWeight.Bold,
                                                        fontFamily = FontFamily.Monospace,
                                                        color = palette.textPrimary,
                                                        maxLines = 1,
                                                        overflow = TextOverflow.Ellipsis,
                                                    )
                                                }
                                                if (n.body.isNotBlank()) {
                                                    Text(
                                                        text = n.body,
                                                        fontSize = 12.sp,
                                                        fontFamily = FontFamily.Monospace,
                                                        color = palette.textSecondary,
                                                        maxLines = 2,
                                                        overflow = TextOverflow.Ellipsis,
                                                    )
                                                }
                                            }
                                            Spacer(Modifier.width(8.dp))
                                            PixelIconButton(
                                                icon = if (n.copied) Icons.Rounded.Check else Icons.Rounded.ContentCopy,
                                                tint = if (n.copied) palette.good else palette.textSecondary,
                                                backgroundColor = palette.surface,
                                                borderColor = palette.border.copy(alpha = 0.55f),
                                                boxSize = 40.dp,
                                                iconSize = 20.dp,
                                                onClick = {
                                                    val combined = listOf(n.title, n.body)
                                                        .filter { it.isNotBlank() }
                                                        .joinToString(": ")
                                                    copyToAndroidClipboard(combined)
                                                    onCopyNotif(n.index)
                                                },
                                            )
                                            Spacer(Modifier.width(6.dp))
                                            Icon(
                                                imageVector = Icons.AutoMirrored.Rounded.OpenInNew,
                                                contentDescription = null,
                                                tint = palette.textMuted,
                                                modifier = Modifier.size(16.dp),
                                            )
                                        }
                                    }
                                }
                            }
                        }
                    }

                    1 -> {
                        if (hub.clips.isEmpty()) {
                            EmptyHubPlaceholder(palette, tr(lang, "История буфера пуста", "Clipboard history is empty"))
                        } else {
                            LazyColumn(verticalArrangement = Arrangement.spacedBy(8.dp)) {
                                items(hub.clips, key = { "${it.index}-${it.timeStr}" }) { c ->
                                    PixelCard(
                                        backgroundColor = palette.surfaceElevated,
                                        borderColor = if (c.copied) palette.good else palette.border.copy(alpha = 0.65f),
                                        borderWidth = 1.5.dp,
                                        shadowOffset = 2.dp,
                                        onClick = {
                                            copyToAndroidClipboard(c.text)
                                            onCopyClip(c.index)
                                        },
                                        modifier = Modifier.fillMaxWidth(),
                                    ) {
                                        Row(verticalAlignment = Alignment.CenterVertically) {
                                            Column(modifier = Modifier.weight(1f)) {
                                                Text(
                                                    text = c.text,
                                                    fontSize = 12.sp,
                                                    fontFamily = FontFamily.Monospace,
                                                    color = palette.textPrimary,
                                                    maxLines = 3,
                                                    overflow = TextOverflow.Ellipsis,
                                                )
                                                Spacer(Modifier.height(3.dp))
                                                Text(
                                                    text = c.timeStr,
                                                    fontSize = 10.5.sp,
                                                    fontFamily = FontFamily.Monospace,
                                                    color = palette.textMuted,
                                                )
                                            }
                                            Spacer(Modifier.width(8.dp))
                                            Icon(
                                                imageVector = if (c.copied) Icons.Rounded.Check else Icons.Rounded.ContentCopy,
                                                contentDescription = null,
                                                tint = if (c.copied) palette.good else palette.textMuted,
                                                modifier = Modifier.size(17.dp),
                                            )
                                        }
                                    }
                                }
                            }
                        }
                    }

                    2 -> {
                        val st = hub.stats
                        LazyColumn(verticalArrangement = Arrangement.spacedBy(10.dp)) {
                            item {
                                Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                                    StatTile(palette, tr(lang, "РАБОТА", "WORK"), st.workText, palette.border, Modifier.weight(1f))
                                    StatTile(palette, tr(lang, "ОТДЫХ", "REST"), st.restText, palette.good, Modifier.weight(1f))
                                    StatTile(palette, tr(lang, "ПЕРЕРЫВ", "BRKS"), st.breaks.toString(), palette.warn, Modifier.weight(0.75f))
                                }
                            }
                            item {
                                PixelCard(
                                    backgroundColor = palette.surfaceElevated,
                                    borderColor = palette.border.copy(alpha = 0.65f),
                                    borderWidth = 1.5.dp,
                                    shadowOffset = 2.dp,
                                    modifier = Modifier.fillMaxWidth(),
                                ) {
                                    Column {
                                        val prog = if (st.breakIntervalMin > 0) {
                                            (st.activeWorkMin.toFloat() / st.breakIntervalMin.toFloat()).coerceIn(0f, 1f)
                                        } else 0f
                                        Row(modifier = Modifier.fillMaxWidth()) {
                                            Text(
                                                text = tr(lang, "ДО ПЕРЕРЫВА", "UNTIL BREAK"),
                                                fontSize = 11.sp,
                                                fontWeight = FontWeight.Bold,
                                                fontFamily = FontFamily.Monospace,
                                                color = palette.textSecondary,
                                                modifier = Modifier.weight(1f),
                                            )
                                            Text(
                                                text = "${st.activeWorkMin}/${st.breakIntervalMin} ${tr(lang, "мин", "m")}",
                                                fontSize = 11.sp,
                                                fontWeight = FontWeight.Bold,
                                                fontFamily = FontFamily.Monospace,
                                                color = palette.textPrimary,
                                            )
                                        }
                                        Spacer(Modifier.height(6.dp))
                                        PixelProgressBar(
                                            fraction = prog,
                                            fillColor = if (prog >= 0.9f) palette.warn else palette.border,
                                            trackColor = Color(0xFF070B13),
                                            borderColor = palette.border.copy(alpha = 0.5f),
                                            height = 10.dp,
                                            segments = 16,
                                            modifier = Modifier.fillMaxWidth(),
                                        )
                                    }
                                }
                            }
                            if (st.history.isNotEmpty()) {
                                item {
                                    Text(
                                        text = tr(lang, "ПОСЛЕДНИЕ ДНИ", "RECENT DAYS"),
                                        fontSize = 11.sp,
                                        fontWeight = FontWeight.Bold,
                                        fontFamily = FontFamily.Monospace,
                                        color = palette.border,
                                    )
                                }
                                items(st.history) { day ->
                                    Box(
                                        modifier = Modifier
                                            .fillMaxWidth()
                                            .background(palette.surfaceElevated)
                                            .border(1.dp, palette.border.copy(alpha = 0.4f))
                                            .padding(horizontal = 10.dp, vertical = 8.dp),
                                    ) {
                                        Row(verticalAlignment = Alignment.CenterVertically) {
                                            Text(
                                                text = day.date,
                                                fontSize = 12.sp,
                                                fontFamily = FontFamily.Monospace,
                                                color = palette.textPrimary,
                                                modifier = Modifier.weight(1f),
                                            )
                                            Text(
                                                text = "${day.workText} · ${day.breaks}×",
                                                fontSize = 12.sp,
                                                fontWeight = FontWeight.Bold,
                                                fontFamily = FontFamily.Monospace,
                                                color = palette.textSecondary,
                                            )
                                        }
                                    }
                                }
                            }
                        }
                    }

                    3 -> {
                        val ty = hub.typing
                        LazyColumn(verticalArrangement = Arrangement.spacedBy(10.dp)) {
                            item {
                                Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                                    StatTile(palette, tr(lang, "СРЕДН.", "AVG"), if (ty.todayAvgCpm > 0) "${ty.todayAvgCpm}" else "—", palette.border, Modifier.weight(1f))
                                    StatTile(palette, tr(lang, "РЕКОРД", "BEST"), if (ty.todayBestCpm > 0) "${ty.todayBestCpm}" else "—", palette.good, Modifier.weight(1f))
                                    StatTile(palette, tr(lang, "СЕССИИ", "RUNS"), "${ty.todaySessions}", palette.textSecondary, Modifier.weight(0.8f))
                                }
                            }
                            if (ty.top.isEmpty()) {
                                item {
                                    EmptyHubPlaceholder(palette, tr(lang, "Рекордов печати пока нет", "No typing records yet"))
                                }
                            } else {
                                item {
                                    Text(
                                        text = tr(lang, "ТОП СКОРОСТИ ПЕЧАТИ", "ALL-TIME TOP CPM"),
                                        fontSize = 11.sp,
                                        fontWeight = FontWeight.Bold,
                                        fontFamily = FontFamily.Monospace,
                                        color = palette.border,
                                    )
                                }
                                items(ty.top.withIndex().toList()) { (i, rec) ->
                                    Box(
                                        modifier = Modifier
                                            .fillMaxWidth()
                                            .background(palette.surfaceElevated)
                                            .border(1.dp, palette.border.copy(alpha = 0.45f))
                                            .padding(horizontal = 10.dp, vertical = 9.dp),
                                    ) {
                                        Row(verticalAlignment = Alignment.CenterVertically) {
                                            Text(
                                                text = "#${i + 1}",
                                                fontSize = 12.sp,
                                                fontWeight = FontWeight.Bold,
                                                fontFamily = FontFamily.Monospace,
                                                color = if (i == 0) palette.warn else palette.textMuted,
                                                modifier = Modifier.width(28.dp),
                                            )
                                            Text(
                                                text = "${rec.cpm} ${tr(lang, "зн/м", "cpm")}",
                                                fontSize = 13.sp,
                                                fontWeight = FontWeight.Bold,
                                                fontFamily = FontFamily.Monospace,
                                                color = palette.textPrimary,
                                                modifier = Modifier.weight(1f),
                                            )
                                            Text(
                                                text = "${rec.keys} · ${rec.timeStr}",
                                                fontSize = 11.sp,
                                                fontFamily = FontFamily.Monospace,
                                                color = palette.textMuted,
                                            )
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }
    }
}

@Composable
private fun StatTile(
    palette: DisplayPalette,
    label: String,
    value: String,
    accent: Color,
    modifier: Modifier = Modifier,
) {
    PixelCard(
        backgroundColor = palette.surfaceElevated,
        borderColor = palette.border.copy(alpha = 0.6f),
        borderWidth = 1.5.dp,
        shadowOffset = 2.dp,
        contentPadding = PaddingValues(horizontal = 10.dp, vertical = 8.dp),
        modifier = modifier,
    ) {
        Column {
            Text(
                text = label,
                fontSize = 10.sp,
                fontWeight = FontWeight.Bold,
                fontFamily = FontFamily.Monospace,
                color = palette.textMuted,
                maxLines = 1,
            )
            Spacer(Modifier.height(4.dp))
            Text(
                text = value,
                fontSize = 15.sp,
                fontWeight = FontWeight.Bold,
                fontFamily = FontFamily.Monospace,
                color = accent,
                maxLines = 1,
            )
        }
    }
}

@Composable
private fun EmptyHubPlaceholder(palette: DisplayPalette, text: String) {
    Box(
        modifier = Modifier
            .fillMaxWidth()
            .height(150.dp),
        contentAlignment = Alignment.Center,
    ) {
        Text(
            text = text,
            fontSize = 12.5.sp,
            fontFamily = FontFamily.Monospace,
            color = palette.textMuted,
        )
    }
}
