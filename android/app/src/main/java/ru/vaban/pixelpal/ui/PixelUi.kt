package ru.vaban.pixelpal.ui

import androidx.compose.foundation.Canvas
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxScope
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.material3.Icon
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.drawBehind
import androidx.compose.ui.draw.drawWithContent
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp

/**
 * Crisp retro pixel-art container matching Pixel Pal Windows (`companion.rs`):
 * sharp 0dp corners, 2dp border, hard offset pixel drop-shadow, optional pixel speech tail.
 */
@Composable
fun PixelCard(
    backgroundColor: Color,
    borderColor: Color,
    modifier: Modifier = Modifier,
    shadowColor: Color = Color(0xAA000000),
    borderWidth: Dp = 2.dp,
    shadowOffset: Dp = 3.dp,
    tailLeft: Boolean = false,
    onClick: (() -> Unit)? = null,
    contentPadding: PaddingValues = PaddingValues(horizontal = 12.dp, vertical = 9.dp),
    content: @Composable BoxScope.() -> Unit,
) {
    val tailPadStart = if (tailLeft) 10.dp else 0.dp
    Box(
        modifier = modifier
            .padding(start = tailPadStart, end = shadowOffset, bottom = shadowOffset)
            .drawBehind {
                val sh = shadowOffset.toPx()
                // Hard pixel drop-shadow (no blur!)
                drawRect(
                    color = shadowColor,
                    topLeft = Offset(sh, sh),
                    size = size,
                )
            }
            .background(backgroundColor)
            .border(borderWidth, borderColor)
            .drawWithContent {
                drawContent()
                // Crisp seamless stepped pixel speech-bubble tail pointing left toward the pet
                if (tailLeft) {
                    val bw = borderWidth.toPx().coerceAtLeast(2f)
                    val step = (bw * 1.5f).coerceAtLeast(3f)
                    val midY = (size.height * 0.5f).coerceIn(step * 3f, (size.height - step * 3f).coerceAtLeast(step * 3f))
                    // Shadow under tail
                    val sh = shadowOffset.toPx()
                    drawRect(shadowColor, Offset(-step * 2f + sh, midY - step + sh), Size(step * 2f, step * 2f))
                    // Outer cyan border steps
                    drawRect(borderColor, Offset(-step * 2f, midY - step * 2f), Size(step * 2f, step * 4f))
                    drawRect(borderColor, Offset(-step * 3f, midY - step), Size(step, step * 2f))
                    // Inner fill drawn OVER the left card border so the tail merges seamlessly!
                    drawRect(backgroundColor, Offset(-step, midY - step), Size(step + bw + 1f, step * 2f))
                    drawRect(backgroundColor, Offset(-step * 2f, midY - step * 0.5f), Size(step, step))
                }
            }
            .let { m -> if (onClick != null) m.clickable { onClick() } else m }
            .padding(contentPadding),
        content = content,
    )
}

@Composable
fun PixelButton(
    text: String,
    backgroundColor: Color,
    borderColor: Color,
    textColor: Color,
    onClick: () -> Unit,
    modifier: Modifier = Modifier,
    enabled: Boolean = true,
    fontSizeSp: Int = 13,
    minHeight: Dp = 44.dp,
    contentPadding: PaddingValues = PaddingValues(horizontal = 14.dp, vertical = 10.dp),
) {
    val alpha = if (enabled) 1f else 0.45f
    Box(
        modifier = modifier
            .padding(end = 2.dp, bottom = 2.dp)
            .drawBehind {
                val sh = 2.dp.toPx()
                drawRect(
                    color = Color(0x99000000),
                    topLeft = Offset(sh, sh),
                    size = size,
                )
            }
            .background(backgroundColor.copy(alpha = backgroundColor.alpha * alpha))
            .border(2.dp, borderColor.copy(alpha = borderColor.alpha * alpha))
            .let { m -> if (enabled) m.clickable { onClick() } else m }
            .height(minHeight)
            .padding(contentPadding),
        contentAlignment = Alignment.Center,
    ) {
        Text(
            text = text,
            fontSize = fontSizeSp.sp,
            fontWeight = FontWeight.Bold,
            fontFamily = FontFamily.Monospace,
            color = textColor.copy(alpha = textColor.alpha * alpha),
            maxLines = 1,
            overflow = TextOverflow.Ellipsis,
        )
    }
}

@Composable
fun PixelIconButton(
    icon: ImageVector,
    tint: Color,
    backgroundColor: Color,
    borderColor: Color,
    onClick: () -> Unit,
    modifier: Modifier = Modifier,
    boxSize: Dp = 46.dp,
    iconSize: Dp = 24.dp,
    fillWidth: Boolean = false,
    contentDescription: String? = null,
) {
    val sizeMod = if (fillWidth) {
        modifier.height(boxSize)
    } else {
        modifier.size(boxSize)
    }
    Box(
        modifier = sizeMod
            .background(backgroundColor)
            .border(2.dp, borderColor)
            .clickable { onClick() },
        contentAlignment = Alignment.Center,
    ) {
        Icon(
            imageVector = icon,
            contentDescription = contentDescription,
            tint = tint,
            modifier = Modifier.size(iconSize),
        )
    }
}

/**
 * Crisp segmented retro pixel progress bar (matches Windows PC Monitor HUD).
 */
@Composable
fun PixelProgressBar(
    fraction: Float,
    fillColor: Color,
    trackColor: Color,
    borderColor: Color,
    modifier: Modifier = Modifier,
    height: Dp = 8.dp,
    segments: Int = 12,
) {
    val clamped = fraction.coerceIn(0f, 1f)
    Canvas(
        modifier = modifier
            .height(height)
            .background(trackColor)
            .border(1.dp, borderColor),
    ) {
        val pad = 2.dp.toPx()
        val gap = 1.5.dp.toPx()
        val availW = (size.width - pad * 2f).coerceAtLeast(1f)
        val availH = (size.height - pad * 2f).coerceAtLeast(1f)
        val segW = ((availW - gap * (segments - 1)) / segments).coerceAtLeast(1f)
        val litCount = (clamped * segments + 0.001f).toInt().coerceIn(0, segments)
        for (i in 0 until segments) {
            val x = pad + i * (segW + gap)
            val col = if (i < litCount) fillColor else fillColor.copy(alpha = 0.12f)
            drawRect(col, Offset(x, pad), Size(segW, availH))
        }
    }
}

// 5x7 crisp retro pixel-art font for clock digits (0-9 and :)
private val PIXEL_DIGITS: Map<Char, Array<String>> = mapOf(
    '0' to arrayOf(
        ".###.",
        "#...#",
        "#..##",
        "#.#.#",
        "##..#",
        "#...#",
        ".###.",
    ),
    '1' to arrayOf(
        "..#..",
        ".##..",
        "..#..",
        "..#..",
        "..#..",
        "..#..",
        ".###.",
    ),
    '2' to arrayOf(
        ".###.",
        "#...#",
        "....#",
        "..##.",
        ".#...",
        "#....",
        "#####",
    ),
    '3' to arrayOf(
        ".###.",
        "#...#",
        "....#",
        "..##.",
        "....#",
        "#...#",
        ".###.",
    ),
    '4' to arrayOf(
        "...#.",
        "..##.",
        ".#.#.",
        "#..#.",
        "#####",
        "...#.",
        "...#.",
    ),
    '5' to arrayOf(
        "#####",
        "#....",
        "####.",
        "....#",
        "....#",
        "#...#",
        ".###.",
    ),
    '6' to arrayOf(
        ".###.",
        "#....",
        "####.",
        "#...#",
        "#...#",
        "#...#",
        ".###.",
    ),
    '7' to arrayOf(
        "#####",
        "....#",
        "...#.",
        "..#..",
        ".#...",
        ".#...",
        ".#...",
    ),
    '8' to arrayOf(
        ".###.",
        "#...#",
        "#...#",
        ".###.",
        "#...#",
        "#...#",
        ".###.",
    ),
    '9' to arrayOf(
        ".###.",
        "#...#",
        "#...#",
        ".####",
        "....#",
        "...#.",
        ".##..",
    ),
    ':' to arrayOf(
        "...",
        ".#.",
        ".#.",
        "...",
        ".#.",
        ".#.",
        "...",
    ),
)

/**
 * True pixel-art digital clock rendered on Canvas with crisp 5x7 bitmap blocks and pixel shadow.
 */
@Composable
fun PixelClockCanvas(
    timeText: String,
    color: Color,
    shadowColor: Color,
    pixelSize: Dp,
    colonVisible: Boolean = true,
    modifier: Modifier = Modifier,
) {
    val chars = timeText.toCharArray()
    var totalCols = 0
    chars.forEachIndexed { idx, ch ->
        val glyph = PIXEL_DIGITS[ch] ?: PIXEL_DIGITS['0']!!
        totalCols += glyph[0].length
        if (idx < chars.lastIndex) totalCols += 1
    }
    val w = pixelSize * totalCols + pixelSize
    val h = pixelSize * 7 + pixelSize

    Canvas(modifier = modifier.width(w).height(h)) {
        val px = pixelSize.toPx()
        val gap = (px * 0.10f).coerceAtMost(1.2f)
        val cell = (px - gap).coerceAtLeast(1f)
        var colX = 0
        chars.forEach { ch ->
            val glyph = PIXEL_DIGITS[ch] ?: PIXEL_DIGITS['0']!!
            val drawGlyph = ch != ':' || colonVisible
            if (drawGlyph) {
                for (row in glyph.indices) {
                    val line = glyph[row]
                    for (col in line.indices) {
                        if (line[col] == '#') {
                            val x = (colX + col) * px
                            val y = row * px
                            drawRect(shadowColor, Offset(x + px * 0.35f, y + px * 0.35f), Size(cell, cell))
                            drawRect(color, Offset(x, y), Size(cell, cell))
                        }
                    }
                }
            }
            colX += glyph[0].length + 1
        }
    }
}
