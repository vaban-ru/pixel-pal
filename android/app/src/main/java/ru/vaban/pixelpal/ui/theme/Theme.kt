package ru.vaban.pixelpal.ui.theme

import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.darkColorScheme
import androidx.compose.material3.lightColorScheme
import androidx.compose.runtime.Composable
import androidx.compose.ui.graphics.Color
import ru.vaban.pixelpal.model.DisplayBgMode

data class DisplayPalette(
    val isDark: Boolean,
    val isAmoled: Boolean,
    val bg: Color,
    val surface: Color,
    val surfaceElevated: Color,
    val border: Color,
    val textPrimary: Color,
    val textSecondary: Color,
    val textMuted: Color,
    val accent: Color,
    val ok: Color,
    val warn: Color,
    val crit: Color,
    val good: Color,
)

fun parseHexColor(hex: String?, fallback: Color): Color {
    if (hex.isNullOrBlank()) return fallback
    val clean = hex.trim().removePrefix("#")
    return try {
        when (clean.length) {
            6 -> Color(0xFF000000L or clean.toLong(16))
            8 -> Color(clean.toLong(16))
            else -> fallback
        }
    } catch (_: Throwable) {
        fallback
    }
}

fun buildDisplayPalette(
    bgMode: DisplayBgMode,
    pcDarkTheme: Boolean,
    skinAccentHex: String,
): DisplayPalette {
    val accent = parseHexColor(skinAccentHex, Color(0xFF50A8EB))
    val effectiveMode = when (bgMode) {
        DisplayBgMode.FOLLOW_PC -> if (pcDarkTheme) DisplayBgMode.GRAPHITE else DisplayBgMode.LIGHT
        else -> bgMode
    }
    return when (effectiveMode) {
        DisplayBgMode.AMOLED -> DisplayPalette(
            isDark = true,
            isAmoled = true,
            bg = Color(0xFF000000),
            surface = Color(0xFF101624),         // Exact companion.rs pixel card bg
            surfaceElevated = Color(0xFF161F33),
            border = Color(0xFF38BDF8),          // Exact companion.rs pixel cyan border
            textPrimary = Color(0xFFF1F5F9),
            textSecondary = Color(0xFFCBD5E1),
            textMuted = Color(0xFF94A3B8),
            accent = accent,
            ok = Color(0xFF38BDF8),
            warn = Color(0xFFF59E0B),
            crit = Color(0xFFEF4444),
            good = Color(0xFF4ADE80),
        )
        DisplayBgMode.GRAPHITE -> DisplayPalette(
            isDark = true,
            isAmoled = false,
            bg = Color(0xFF0B101B),
            surface = Color(0xFF101624),
            surfaceElevated = Color(0xFF182235),
            border = Color(0xFF38BDF8),
            textPrimary = Color(0xFFF1F5F9),
            textSecondary = Color(0xFFCBD5E1),
            textMuted = Color(0xFF94A3B8),
            accent = accent,
            ok = Color(0xFF38BDF8),
            warn = Color(0xFFF59E0B),
            crit = Color(0xFFEE686F),
            good = Color(0xFF4ADE80),
        )
        else -> DisplayPalette(
            isDark = false,
            isAmoled = false,
            bg = Color(0xFFE8EEF5),
            surface = Color(0xFFFFFFFF),
            surfaceElevated = Color(0xFFF1F5F9),
            border = Color(0xFF0284C7),
            textPrimary = Color(0xFF0F172A),
            textSecondary = Color(0xFF334155),
            textMuted = Color(0xFF64748B),
            accent = accent,
            ok = Color(0xFF0284C7),
            warn = Color(0xFFD97706),
            crit = Color(0xFFDC2626),
            good = Color(0xFF16A34A),
        )
    }
}

@Composable
fun PixelPalTheme(
    palette: DisplayPalette,
    content: @Composable () -> Unit,
) {
    val scheme = if (palette.isDark) {
        darkColorScheme(
            primary = palette.accent,
            onPrimary = Color.White,
            background = palette.bg,
            onBackground = palette.textPrimary,
            surface = palette.surface,
            onSurface = palette.textPrimary,
            surfaceVariant = palette.surfaceElevated,
            onSurfaceVariant = palette.textSecondary,
            outline = palette.border,
            error = palette.crit,
        )
    } else {
        lightColorScheme(
            primary = palette.accent,
            onPrimary = Color.White,
            background = palette.bg,
            onBackground = palette.textPrimary,
            surface = palette.surface,
            onSurface = palette.textPrimary,
            surfaceVariant = palette.surfaceElevated,
            onSurfaceVariant = palette.textSecondary,
            outline = palette.border,
            error = palette.crit,
        )
    }

    MaterialTheme(
        colorScheme = scheme,
        content = content,
    )
}
