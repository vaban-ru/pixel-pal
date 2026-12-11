package ru.vaban.pixelpal.engine

import android.content.Context
import android.graphics.Bitmap
import androidx.compose.ui.graphics.ImageBitmap
import androidx.compose.ui.graphics.asImageBitmap
import org.json.JSONObject
import java.io.File
import kotlin.math.PI
import kotlin.math.cos
import kotlin.math.floor
import kotlin.math.max
import kotlin.math.min
import kotlin.math.roundToInt
import kotlin.math.sin
import kotlin.math.sqrt

const val STAGE_W = 180
const val STAGE_H = 158
const val STAGE_CX = STAGE_W / 2
const val STAGE_CY = STAGE_H / 2 + 4

enum class CompanionMood {
    Neutral, Happy, Excited, Surprised, Angry, Sleepy, Talking, Heart,
    Sad, Bored, Thinking, Focus, Suspicious, Smug, Glitch, Dizzy, Wink, Yawn
}

enum class IdleSceneKind {
    None, CoffeeBreak, ButterflyChase, Juggling, Stroll, WaveHello,
    ReadingChill, GamingHandheld, NapPillow
}

data class RenderState(
    val mood: CompanionMood = CompanionMood.Neutral,
    val blinkStage: Int = 0,
    val talkPhase: Int = 0,
    val gazeX: Float = 0f,
    val gazeY: Float = 0f,
    val bobY: Float = 0f,
    val shakeX: Float = 0f,
    val walkX: Float = 0f,
    val pupilSize: String = "M",
    val bodyFrame: String = "base",
    val idleScene: IdleSceneKind = IdleSceneKind.None,
    val sceneProgress: Float = 0f,
    val butterflyPos: IntArray? = null,
    val strollDir: Int = 0,
    val blushAlpha: Float = 0f,
    val glitchIntensity: Float = 0f,
    val pettingLevel: Float = 0f,
    val vfxTime: Float = 0f,
    val showShadow: Boolean = true,
    val showPillow: Boolean = false,
    val preferLeft: Boolean = false,
    val activity: String = "idle",
    val isMusic: Boolean = false,
    val isWatching: Boolean = false,
    val isInCall: Boolean = false,
    val animFrame: Int = 0,
    val showHeadphones: Boolean = false,
    val audioBands: FloatArray = FloatArray(5),
    val equippedAccessory: String? = null,
)

data class EyeFrameSpec(
    val pupil: String?,
    val boxRect: IntArray?,
)

data class EyesConfig(
    val eyeL: String = "eyeL",
    val eyeR: String = "eyeR",
    val pupilL: String = "pupil",
    val pupilR: String = "pupil",
    val frontL: String = "frontL",
    val frontR: String = "frontR",
    val shiftX: Float = 3f,
    val shiftY: Float = 2f,
    val converge: Float = 1f,
    val pupilDefault: String = "M",
    val frames: Map<String, EyeFrameSpec> = emptyMap(),
)

data class SkinMeta(
    val id: String,
    val name: String,
    val accent: String,
    val isFromPc: Boolean = false,
)

class CompiledFrame(
    val width: Int,
    val height: Int,
    val pixels: IntArray, // ARGB8888
)

class CompiledSprite(
    val anchorX: Int,
    val anchorY: Int,
    val width: Int,
    val height: Int,
    val minX: Int,
    val maxX: Int,
    val minY: Int,
    val maxY: Int,
    val frames: Map<String, CompiledFrame>,
    val firstFrame: String,
) {
    fun frame(name: String): CompiledFrame? = frames[name] ?: frames[firstFrame]
}

class CompiledSkin(
    val id: String,
    val name: String,
    val accent: String,
    val sprites: Map<String, CompiledSprite>,
    val props: Map<String, CompiledSprite>,
    val eyes: EyesConfig,
    val eyeOffsetX: Int,
    val eyeOffsetY: Int,
    val mouthOffsetX: Int,
    val mouthOffsetY: Int,
    val faceBaseName: String,
    val mouthName: String,
    val headphonesName: String?,
    val accessoryName: String?,
    val relLeft: Int,
    val relRight: Int,
    val relTop: Int,
    val relBottom: Int,
) {
    fun getProp(name: String): CompiledSprite? = sprites[name] ?: props[name]

    companion object {
        private fun parseHexArgb(hex: String): Int? {
            val h = hex.trim().removePrefix("#")
            if (h.length != 6) return null
            return try {
                (0xFF000000L or h.toLong(16)).toInt()
            } catch (_: Throwable) {
                null
            }
        }

        fun compileFromJson(rawJson: String): CompiledSkin? {
            return try {
                val root = JSONObject(rawJson)
                val id = root.optString("id", "clawd")
                val name = root.optString("name", "Clawd")
                val accent = root.optString("accent", "#50a8eb").ifBlank { "#50a8eb" }

                val rawColors = HashMap<String, String>()
                rawColors.putAll(ActivitySprites.PROP_COLORS)
                rawColors["main"] = "#7dd3fc"
                rawColors["light"] = "#e0f2fe"
                rawColors["dark"] = "#1e293b"
                rawColors["hi"] = "#ffffff"
                rawColors["rim"] = "#94a3b8"
                rawColors["bg"] = "#0f172a"
                rawColors["pink"] = "#ff6fb1"
                rawColors["glove"] = "#f2f7ff"
                rawColors["pupil"] = "#0f172a"
                rawColors["eyelid"] = "#334155"
                rawColors["snow"] = "#f8fafc"
                rawColors["main"] = accent

                val colorsObj = root.optJSONObject("colors")
                val skinColors = HashMap<String, String>()
                if (colorsObj != null) {
                    val it = colorsObj.keys()
                    while (it.hasNext()) {
                        val k = it.next()
                        val v = colorsObj.optString(k)
                        if (v.isNotEmpty()) {
                            rawColors[k] = v
                            skinColors[k] = v
                        }
                    }
                }
                val bodyCol = skinColors["body"]
                    ?: skinColors["terra"]
                    ?: skinColors["steel"]
                    ?: skinColors["metal"]
                    ?: accent
                rawColors["main"] = bodyCol

                val hiCol = skinColors["hi"]
                    ?: skinColors["terraHi"]
                    ?: skinColors["steelHi"]
                    ?: skinColors["highlight"]
                    ?: skinColors["light"]
                if (hiCol != null) rawColors["light"] = hiCol

                val palette = HashMap<String, Int>()
                for ((k, hex) in rawColors) {
                    parseHexArgb(hex)?.let { palette[k] = it }
                }

                val rawSprites = LinkedHashMap<String, RawSpriteDef>()
                val sprObj = root.optJSONObject("sprites")
                if (sprObj != null) {
                    val it = sprObj.keys()
                    while (it.hasNext()) {
                        val sName = it.next()
                        val sd = sprObj.optJSONObject(sName) ?: continue
                        val mirror = sd.optString("mirror").takeIf { !sd.isNull("mirror") && it.isNotEmpty() }
                        val keysMap = HashMap<String, String>()
                        sd.optJSONObject("keys")?.let { ko ->
                            val ki = ko.keys()
                            while (ki.hasNext()) {
                                val kk = ki.next()
                                keysMap[kk] = ko.optString(kk)
                            }
                        }
                        val anchorArr = sd.optJSONArray("anchor")?.let { a ->
                            if (a.length() >= 2) intArrayOf(a.optInt(0), a.optInt(1)) else null
                        }
                        val framesObj = sd.optJSONObject("frames")
                        val framesMap = if (framesObj != null) {
                            val fm = LinkedHashMap<String, List<String>>()
                            val fi = framesObj.keys()
                            while (fi.hasNext()) {
                                val fk = fi.next()
                                val arr = framesObj.optJSONArray(fk) ?: continue
                                val rows = ArrayList<String>(arr.length())
                                for (i in 0 until arr.length()) rows.add(arr.optString(i))
                                fm[fk] = rows
                            }
                            fm
                        } else null
                        rawSprites[sName] = RawSpriteDef(keysMap, anchorArr, framesMap, mirror)
                    }
                }

                val sprites = HashMap<String, CompiledSprite>()
                for ((sName, def) in rawSprites) {
                    if (def.mirror == null) {
                        compileSpriteDef(def, palette, null)?.let { sprites[sName] = it }
                    }
                }
                for ((sName, def) in rawSprites) {
                    val mTarget = def.mirror ?: continue
                    val base = sprites[mTarget] ?: continue
                    compileSpriteDef(def, palette, base)?.let { sprites[sName] = it }
                }

                val props = HashMap<String, CompiledSprite>()
                for ((pName, def) in ActivitySprites.DEFAULT_PROPS) {
                    compileSpriteDef(def, palette, null)?.let { props[pName] = it }
                }

                val eyesObj = root.optJSONObject("eyes")
                val eyeRef = eyesObj?.optJSONObject("sprites")
                val shiftArr = eyesObj?.optJSONArray("shift")
                val eyeFrames = HashMap<String, EyeFrameSpec>()
                eyesObj?.optJSONObject("frames")?.let { ef ->
                    val fi = ef.keys()
                    while (fi.hasNext()) {
                        val fk = fi.next()
                        val fo = ef.optJSONObject(fk) ?: continue
                        val pupil = fo.optString("pupil").takeIf { !fo.isNull("pupil") && it.isNotEmpty() }
                        val box = fo.optJSONArray("box")?.let { b ->
                            if (b.length() >= 4) intArrayOf(b.optInt(0), b.optInt(1), b.optInt(2), b.optInt(3)) else null
                        }
                        eyeFrames[fk] = EyeFrameSpec(pupil, box)
                    }
                }
                val eyesCfg = EyesConfig(
                    eyeL = eyeRef?.optString("eyeL")?.ifEmpty { "eyeL" } ?: "eyeL",
                    eyeR = eyeRef?.optString("eyeR")?.ifEmpty { "eyeR" } ?: "eyeR",
                    pupilL = eyeRef?.optString("pupilL")?.ifEmpty { "pupil" } ?: "pupil",
                    pupilR = eyeRef?.optString("pupilR")?.ifEmpty { "pupil" } ?: "pupil",
                    frontL = eyeRef?.optString("frontL")?.ifEmpty { "frontL" } ?: "frontL",
                    frontR = eyeRef?.optString("frontR")?.ifEmpty { "frontR" } ?: "frontR",
                    shiftX = shiftArr?.optDouble(0, 3.0)?.toFloat() ?: 3f,
                    shiftY = shiftArr?.optDouble(1, 2.0)?.toFloat() ?: 2f,
                    converge = eyesObj?.optDouble("converge", 1.0)?.toFloat() ?: 1f,
                    pupilDefault = eyesObj?.optString("pupilDefault")?.ifEmpty { "M" } ?: "M",
                    frames = eyeFrames,
                )

                val faceBaseName = root.optString("faceBase").ifEmpty { "faceBase" }
                val mouthName = root.optString("mouth").ifEmpty { "mouth" }
                val hpName = root.optString("headphones").takeIf { !root.isNull("headphones") && it.isNotEmpty() }
                val accName = root.optString("accessory").takeIf { !root.isNull("accessory") && it.isNotEmpty() }

                val layoutObj = root.optJSONObject("layout")
                val eyeOff = layoutObj?.optJSONArray("eyeOffset")
                val mouthOff = layoutObj?.optJSONArray("mouthOffset")
                val eyeOffX = eyeOff?.optInt(0, 33) ?: 33
                val eyeOffY = eyeOff?.optInt(1, -7) ?: -7
                val mouthOffX = mouthOff?.optInt(0, 0) ?: 0
                val mouthOffY = mouthOff?.optInt(1, 21) ?: 21

                val fb = sprites[faceBaseName]
                val relLeft = fb?.let { it.minX - it.anchorX } ?: -48
                val relRight = fb?.let { it.maxX - it.anchorX } ?: 48
                val relTop = fb?.let { it.minY - it.anchorY } ?: -36
                val relBottom = fb?.let { it.maxY - it.anchorY } ?: 46

                CompiledSkin(
                    id = id,
                    name = name,
                    accent = accent,
                    sprites = sprites,
                    props = props,
                    eyes = eyesCfg,
                    eyeOffsetX = eyeOffX,
                    eyeOffsetY = eyeOffY,
                    mouthOffsetX = mouthOffX,
                    mouthOffsetY = mouthOffY,
                    faceBaseName = faceBaseName,
                    mouthName = mouthName,
                    headphonesName = hpName,
                    accessoryName = accName,
                    relLeft = relLeft,
                    relRight = relRight,
                    relTop = relTop,
                    relBottom = relBottom,
                )
            } catch (_: Throwable) {
                null
            }
        }

        private fun compileSpriteDef(
            def: RawSpriteDef,
            palette: Map<String, Int>,
            mirrorSrc: CompiledSprite?,
        ): CompiledSprite? {
            if (mirrorSrc != null) {
                val mirroredFrames = HashMap<String, CompiledFrame>()
                for ((fk, cf) in mirrorSrc.frames) {
                    val w = cf.width
                    val h = cf.height
                    val px = IntArray(w * h)
                    for (y in 0 until h) {
                        val row = y * w
                        for (x in 0 until w) {
                            px[row + (w - 1 - x)] = cf.pixels[row + x]
                        }
                    }
                    mirroredFrames[fk] = CompiledFrame(w, h, px)
                }
                val ax = mirrorSrc.width - 1 - mirrorSrc.anchorX
                val ay = mirrorSrc.anchorY
                val f0 = mirroredFrames[mirrorSrc.firstFrame]
                val b = if (f0 != null) computeBounds(f0) else intArrayOf(mirrorSrc.minX, mirrorSrc.maxX, mirrorSrc.minY, mirrorSrc.maxY)
                return CompiledSprite(ax, ay, mirrorSrc.width, mirrorSrc.height, b[0], b[1], b[2], b[3], mirroredFrames, mirrorSrc.firstFrame)
            }

            val framesRaw = def.frames ?: return null
            if (framesRaw.isEmpty()) return null
            val firstKey = if (framesRaw.containsKey("base")) "base" else framesRaw.keys.first()
            val firstRows = framesRaw[firstKey] ?: return null
            val height = firstRows.size
            val width = firstRows.firstOrNull()?.length ?: 0
            val ax = def.anchor?.getOrNull(0) ?: (width / 2)
            val ay = def.anchor?.getOrNull(1) ?: (height / 2)

            val compiledFrames = HashMap<String, CompiledFrame>()
            for ((fk, rows) in framesRaw) {
                val fh = rows.size
                val fw = rows.firstOrNull()?.length ?: 0
                val pixels = IntArray(max(0, fw) * max(0, fh))
                for (y in 0 until fh) {
                    val rowStr = rows[y]
                    val rowOff = y * fw
                    val len = min(fw, rowStr.length)
                    for (x in 0 until len) {
                        val ch = rowStr[x]
                        if (ch == '.' || ch == ' ') continue
                        val cName = def.keys[ch.toString()] ?: continue
                        val argb = palette[cName] ?: continue
                        pixels[rowOff + x] = argb
                    }
                }
                compiledFrames[fk] = CompiledFrame(fw, fh, pixels)
            }

            val f0 = compiledFrames[firstKey]
            val b = if (f0 != null) computeBounds(f0) else intArrayOf(0, max(0, width - 1), 0, max(0, height - 1))
            return CompiledSprite(ax, ay, width, height, b[0], b[1], b[2], b[3], compiledFrames, firstKey)
        }

        private fun computeBounds(f: CompiledFrame): IntArray {
            var minX = f.width
            var maxX = -1
            var minY = f.height
            var maxY = -1
            for (y in 0 until f.height) {
                val row = y * f.width
                for (x in 0 until f.width) {
                    if ((f.pixels[row + x] ushr 24) > 0) {
                        if (x < minX) minX = x
                        if (x > maxX) maxX = x
                        if (y < minY) minY = y
                        if (y > maxY) maxY = y
                    }
                }
            }
            return if (maxX >= minX && maxY >= minY) {
                intArrayOf(minX, maxX, minY, maxY)
            } else {
                intArrayOf(0, max(0, f.width - 1), 0, max(0, f.height - 1))
            }
        }
    }
}

class SkinRepository(private val context: Context) {
    private val builtinIds = listOf("clawd", "robo-cube", "clippy", "cyber-octopus", "friendly-ghost")
    private val compiledCache = HashMap<String, CompiledSkin>()

    private fun cachedPcSkinFile(): File = File(context.filesDir, "cached_pc_skin.json")

    fun saveSyncedPcSkin(skinJson: String): CompiledSkin? {
        return try {
            val compiled = CompiledSkin.compileFromJson(skinJson) ?: return null
            cachedPcSkinFile().writeText(skinJson, Charsets.UTF_8)
            compiledCache["pc_synced"] = compiled
            compiledCache[compiled.id] = compiled
            compiled
        } catch (_: Throwable) {
            null
        }
    }

    fun listAvailableSkins(): List<SkinMeta> {
        val out = ArrayList<SkinMeta>()
        val seen = HashSet<String>()

        // Check synced custom PC skin first (if not one of built-in 5)
        val pcFile = cachedPcSkinFile()
        if (pcFile.exists()) {
            try {
                val raw = pcFile.readText(Charsets.UTF_8)
                val o = JSONObject(raw)
                val id = o.optString("id")
                val name = o.optString("name", id)
                val accent = o.optString("accent", "#50a8eb").ifBlank { "#50a8eb" }
                if (id.isNotBlank() && !builtinIds.contains(id)) {
                    out.add(SkinMeta(id = "pc_synced", name = "$name (PC)", accent = accent, isFromPc = true))
                    seen.add("pc_synced")
                }
            } catch (_: Throwable) {
            }
        }

        for (id in builtinIds) {
            if (seen.add(id)) {
                val raw = readAssetSkin(id) ?: continue
                try {
                    val o = JSONObject(raw)
                    out.add(
                        SkinMeta(
                            id = id,
                            name = o.optString("name", id),
                            accent = o.optString("accent", "#50a8eb").ifBlank { "#50a8eb" },
                        )
                    )
                } catch (_: Throwable) {
                }
            }
        }
        return out
    }

    fun loadSkin(skinId: String): CompiledSkin {
        compiledCache[skinId]?.let { return it }

        if (skinId == "pc_synced" || !builtinIds.contains(skinId)) {
            val pcFile = cachedPcSkinFile()
            if (pcFile.exists()) {
                try {
                    val raw = pcFile.readText(Charsets.UTF_8)
                    val parsed = CompiledSkin.compileFromJson(raw)
                    if (parsed != null && (skinId == "pc_synced" || parsed.id == skinId)) {
                        compiledCache[skinId] = parsed
                        return parsed
                    }
                } catch (_: Throwable) {
                }
            }
        }

        val assetRaw = readAssetSkin(skinId) ?: readAssetSkin("clawd")!!
        val compiled = CompiledSkin.compileFromJson(assetRaw)
            ?: CompiledSkin.compileFromJson(readAssetSkin("clawd")!!)!!
        compiledCache[skinId] = compiled
        return compiled
    }

    private fun readAssetSkin(id: String): String? {
        return try {
            context.assets.open("skins/$id.json").bufferedReader(Charsets.UTF_8).use { it.readText() }
        } catch (_: Throwable) {
            null
        }
    }
}

class PixelStage {
    val pixels = IntArray(STAGE_W * STAGE_H)

    fun clear() {
        pixels.fill(0)
    }

    private fun argb(r: Int, g: Int, b: Int, a: Int = 255): Int =
        ((a and 0xFF) shl 24) or ((r and 0xFF) shl 16) or ((g and 0xFF) shl 8) or (b and 0xFF)

    private fun withAlpha(col: Int, alphaMul: Float): Int {
        val a = (((col ushr 24) and 0xFF) * alphaMul.coerceIn(0f, 1f)).roundToInt()
        return (a shl 24) or (col and 0x00FFFFFF)
    }

    fun blendPx(x: Int, y: Int, src: Int) {
        val sa = (src ushr 24) and 0xFF
        if (sa == 0 || x < 0 || y < 0 || x >= STAGE_W || y >= STAGE_H) return
        val idx = y * STAGE_W + x
        if (sa == 255) {
            pixels[idx] = src
            return
        }
        val dst = pixels[idx]
        val da = (dst ushr 24) and 0xFF
        val invSa = 255 - sa
        val outA = sa + (da * invSa + 127) / 255
        if (outA == 0) return
        val sr = (src ushr 16) and 0xFF
        val sg = (src ushr 8) and 0xFF
        val sb = src and 0xFF
        val dr = (dst ushr 16) and 0xFF
        val dg = (dst ushr 8) and 0xFF
        val db = dst and 0xFF
        val r = min(255, (sr * sa + dr * da * invSa / 255 + outA / 2) / outA)
        val g = min(255, (sg * sa + dg * da * invSa / 255 + outA / 2) / outA)
        val b = min(255, (sb * sa + db * da * invSa / 255 + outA / 2) / outA)
        pixels[idx] = (min(255, outA) shl 24) or (r shl 16) or (g shl 8) or b
    }

    fun fillRect(x: Int, y: Int, w: Int, h: Int, col: Int) {
        if (((col ushr 24) and 0xFF) == 0 || w <= 0 || h <= 0) return
        val x0 = max(0, x)
        val y0 = max(0, y)
        val x1 = min(STAGE_W, x + w)
        val y1 = min(STAGE_H, y + h)
        for (py in y0 until y1) {
            for (px in x0 until x1) {
                blendPx(px, py, col)
            }
        }
    }

    fun drawSprite(
        sp: CompiledSprite?,
        frameName: String,
        px: Int,
        py: Int,
        tint: Int? = null,
        alpha: Float = 1f,
        glitchLevel: Float = 0f,
        vfxTime: Float = 0f,
    ) {
        if (sp == null) return
        val frame = sp.frame(frameName) ?: return
        val ax = sp.anchorX
        val ay = sp.anchorY
        val fw = frame.width
        val fh = frame.height
        val useGlitch = glitchLevel > 0.05f
        val glitchTick = floor(vfxTime * 18.0)

        for (r in 0 until fh) {
            var sliceShift = 0
            if (useGlitch) {
                val band = (r / 6).toDouble()
                val hash = sin(band * 12.9898 + glitchTick * 78.233) * 43758.5453
                val frac = hash - floor(hash)
                if (frac > 0.72) {
                    sliceShift = ((frac - 0.86) * 24.0 * glitchLevel).roundToInt()
                }
            }
            val dy = py + r - ay
            if (dy < 0 || dy >= STAGE_H) continue
            val rowOff = r * fw
            for (c in 0 until fw) {
                val src = frame.pixels[rowOff + c]
                if ((src ushr 24) == 0) continue
                val col = when {
                    tint != null -> withAlpha(tint, alpha)
                    kotlin.math.abs(alpha - 1f) < 0.001f -> src
                    else -> withAlpha(src, alpha)
                }
                blendPx(px + c - ax + sliceShift, dy, col)
            }
        }
    }

    fun toImageBitmap(): ImageBitmap {
        val bmp = Bitmap.createBitmap(STAGE_W, STAGE_H, Bitmap.Config.ARGB_8888)
        bmp.setPixels(pixels, 0, STAGE_W, 0, 0, STAGE_W, STAGE_H)
        return bmp.asImageBitmap()
    }

    fun render(compiled: CompiledSkin, state: RenderState) {
        clear()
        val walkX = state.walkX.roundToInt()
        val shakeX = state.shakeX.roundToInt()
        val bobY = state.bobY.roundToInt()

        val cx = STAGE_CX + walkX + shakeX
        val cy = STAGE_CY + bobY

        val baseBodyTop = STAGE_CY + compiled.relTop
        val bodyTop = cy + compiled.relTop
        val bodyLeft = cx + compiled.relLeft
        val bodyRight = cx + compiled.relRight
        val bodyHalfW = max(20, (compiled.relRight - compiled.relLeft) / 2)
        val baseBodyBottom = STAGE_CY + compiled.relBottom
        val bodyBottom = cy + compiled.relBottom
        val sideSign = if (state.preferLeft) -1 else 1

        val vfxTime = state.vfxTime
        val glitchLevel = when {
            state.glitchIntensity > 0f -> state.glitchIntensity
            state.mood == CompanionMood.Glitch -> 0.85f
            else -> 0f
        }

        val scene = state.idleScene
        val sceneP = state.sceneProgress.coerceIn(0f, 1f)
        val drawPillow = state.showPillow || scene == IdleSceneKind.NapPillow

        // 0. Ground shadow
        if (state.showShadow && !drawPillow) {
            val liftPx = max(0, -bobY).toFloat()
            val sScale = max(0.6f, 1f - liftPx * 0.025f)
            val sAlpha = max(0.08f, 0.22f - liftPx * 0.008f)
            val sRx = max(18, (bodyHalfW * 0.68f * sScale).roundToInt())
            val sRy = max(2, (3.5f * sScale).roundToInt())
            val sY = min(STAGE_H - 5, baseBodyBottom + 2)
            val sX = STAGE_CX + walkX
            val col = argb(8, 12, 22, (sAlpha * 255f).roundToInt())
            val denom = (sRy + 0.8f) * (sRy + 0.8f)
            var dy = -sRy
            while (dy <= sRy) {
                val span = (sRx * sqrt(max(0f, 1f - (dy * dy) / denom))).roundToInt()
                if (span > 0) fillRect(sX - span, sY + dy, span * 2, 2, col)
                dy += 2
            }
        }

        // 0.5 Pillow & stroll dust
        if (drawPillow) {
            val py = min(STAGE_H - 12, baseBodyBottom - 2)
            drawSprite(compiled.getProp("propPillow"), "on", STAGE_CX + walkX, py)
        }
        if (scene == IdleSceneKind.Stroll && state.strollDir != 0) {
            val dustPhase = if ((vfxTime * 7f).toInt() % 2 == 0) "a" else "b"
            val dustX = cx - state.strollDir * (min(bodyHalfW, 42) + 4)
            drawSprite(compiled.getProp("propDustPuff"), dustPhase, dustX, baseBodyBottom - 3)
        }

        val eyeLx = cx - compiled.eyeOffsetX
        val eyeRx = cx + compiled.eyeOffsetX
        val eyeY = cy + compiled.eyeOffsetY
        val mouthX = cx + compiled.mouthOffsetX
        val mouthY = cy + compiled.mouthOffsetY

        // 1. Body base
        val faceBase = compiled.sprites[compiled.faceBaseName]
        val bodyFrame = pickBodyFrame(faceBase, state.bodyFrame)
        if (glitchLevel > 0.12f && faceBase != null) {
            val rgbOff = max(2, (3f * glitchLevel).roundToInt())
            drawSprite(faceBase, bodyFrame, cx - rgbOff, cy, argb(0x22, 0xd3, 0xee), 0.28f * glitchLevel, glitchLevel, vfxTime)
            drawSprite(faceBase, bodyFrame, cx + rgbOff, cy, argb(0xf4, 0x3f, 0x5e), 0.28f * glitchLevel, glitchLevel, vfxTime)
        }
        drawSprite(faceBase, bodyFrame, cx, cy, null, 1f, if (glitchLevel > 0.15f) glitchLevel else 0f, vfxTime)

        // 2. Eyes + Pupils + Front overlays
        val eyes = compiled.eyes
        val eyeL = compiled.sprites[eyes.eyeL]
        val eyeR = compiled.sprites[eyes.eyeR]
        val frontL = compiled.sprites[eyes.frontL]
        val frontR = compiled.sprites[eyes.frontR]
        val pupilL = compiled.sprites[eyes.pupilL]
        val pupilR = compiled.sprites[eyes.pupilR]

        val (eyeFrameL, eyeFrameR) = pickEyeFrames(eyes, state.mood, state.blinkStage)
        val specL = eyes.frames[eyeFrameL]
        val specR = eyes.frames[eyeFrameR]
        val pupilSize = if (pupilL?.frames?.containsKey(state.pupilSize) == true) state.pupilSize else eyes.pupilDefault

        drawSprite(eyeL, eyeFrameL, eyeLx, eyeY)
        drawSprite(eyeR, eyeFrameR, eyeRx, eyeY)

        fun showPupil(spec: EyeFrameSpec?): Boolean =
            if (spec != null) spec.pupil == "auto"
            else state.blinkStage != 2 && state.mood != CompanionMood.Sleepy && state.mood != CompanionMood.Yawn

        val showPl = showPupil(specL)
        val showPr = showPupil(specR)

        if ((showPl || showPr) && pupilL != null && eyeL != null) {
            val gx = state.gazeX.coerceIn(-1f, 1f)
            val gy = state.gazeY.coerceIn(-1f, 1f)
            fun computePos(eyeSp: CompiledSprite, eyeCx: Int, isRight: Boolean, spec: EyeFrameSpec?): Pair<Int, Int> {
                val box = spec?.boxRect
                return if (box != null) {
                    var x0 = box[0]
                    val y0 = box[1]
                    var x1 = box[2]
                    val y1 = box[3]
                    if (isRight) {
                        val nx0 = eyeSp.width - 1 - x1
                        val nx1 = eyeSp.width - 1 - x0
                        x0 = nx0
                        x1 = nx1
                    }
                    val midX = (x0 + x1) * 0.5f
                    val midY = (y0 + y1) * 0.5f
                    val halfX = max(0f, (x1 - x0) * 0.5f)
                    val halfY = max(0f, (y1 - y0) * 0.5f)
                    val conv = if (isRight) -eyes.converge * max(0f, -gx) else eyes.converge * max(0f, gx)
                    val lx = (midX + gx * halfX + conv * 0.5f).roundToInt().coerceIn(x0, x1)
                    val ly = (midY + gy * halfY).roundToInt().coerceIn(y0, y1)
                    (eyeCx - eyeSp.anchorX + lx) to (eyeY - eyeSp.anchorY + ly)
                } else {
                    (eyeCx + eyes.shiftX * gx).roundToInt() to (eyeY + eyes.shiftY * gy).roundToInt()
                }
            }
            if (showPl) {
                val (plx, ply) = computePos(eyeL, eyeLx, false, specL)
                drawSprite(pupilL, pupilSize, plx, ply)
            }
            if (showPr && eyeR != null && pupilR != null) {
                val (prx, pry) = computePos(eyeR, eyeRx, true, specR)
                drawSprite(pupilR, pupilSize, prx, pry)
            }
        }

        drawSprite(frontL, eyeFrameL, eyeLx, eyeY)
        drawSprite(frontR, eyeFrameR, eyeRx, eyeY)

        // 2.5 Blush
        val blush = when {
            state.blushAlpha > 0f -> state.blushAlpha.coerceIn(0f, 1f)
            state.mood == CompanionMood.Heart -> 0.8f
            else -> 0f
        }
        if (blush > 0.08f && eyeL != null && eyeR != null) {
            val by = eyeY + (eyeL.height * 0.5f).roundToInt() + 3
            val blx = eyeLx - (eyeL.width * 0.15f).roundToInt()
            val brx = eyeRx + (eyeR.width * 0.15f).roundToInt()
            val col = argb(255, 107, 157, (blush * 0.65f * 255f).roundToInt())
            fillRect(blx - 4, by, 8, 4, col)
            fillRect(brx - 4, by, 8, 4, col)
        }

        // 3. Mouth
        val mouth = compiled.sprites[compiled.mouthName]
        val happyOpenAct = state.mood == CompanionMood.Neutral && state.talkPhase == 0 &&
            (state.isMusic || state.activity == "music" || state.isWatching || scene == IdleSceneKind.Juggling)
        val mouthFrame = if (happyOpenAct) pickMouthFrame(mouth, CompanionMood.Happy, 0)
        else pickMouthFrame(mouth, state.mood, state.talkPhase)
        drawSprite(mouth, mouthFrame, mouthX, mouthY)

        // 4. Glasses
        if (eyeL != null && eyeR != null) {
            if (state.isWatching) {
                drawAlignedGlasses(eyeL, eyeR, eyeLx, eyeRx, eyeY, "3d")
            } else if (state.equippedAccessory == "deal_glasses") {
                drawAlignedGlasses(eyeL, eyeR, eyeLx, eyeRx, eyeY, "deal")
            }
        }

        // 5. Headphones & skin accessory
        compiled.accessoryName?.let { compiled.sprites[it] }?.let { drawSprite(it, "on", cx, cy) }
        val wearHp = state.showHeadphones || state.isMusic || state.activity == "music"
        if (state.equippedAccessory == "gold_headphones") {
            drawSprite(compiled.getProp("accGoldHeadphones"), "on", cx, bodyTop + 14)
        } else if (wearHp) {
            compiled.headphonesName?.let { compiled.sprites[it] }?.let { drawSprite(it, "on", cx, cy) }
        }

        // Head accessories
        when (state.equippedAccessory) {
            "crown" -> drawSprite(compiled.getProp("accCrown"), "on", cx, bodyTop + 3)
            "night_cap" -> drawSprite(compiled.getProp("accNightCap"), "on", cx + 2, bodyTop + 4)
            "halo" -> {
                val hf = (sin(vfxTime * 3.2) * 2.0).roundToInt()
                drawSprite(compiled.getProp("accHalo"), "on", cx, bodyTop - 5 + hf)
            }
            "top_hat" -> drawSprite(compiled.getProp("accTopHat"), "on", cx, bodyTop + 3)
        }

        // 5.5 Idle mini-scenes
        when (scene) {
            IdleSceneKind.CoffeeBreak -> {
                val lift = when {
                    sceneP < 0.2f -> sceneP / 0.2f
                    sceneP < 0.72f -> 1f
                    else -> max(0f, 1f - (sceneP - 0.72f) / 0.28f)
                }
                val sip = if (sceneP in 0.36f..0.66f) ((vfxTime * 5f).toInt() % 2) * -2 else 0
                val coffeeSign = if (state.preferLeft) -1 else 1
                val startX = if (coffeeSign < 0) bodyLeft - 10 else bodyRight + 10
                val endX = cx + coffeeSign * 8
                val mugX = (startX + (endX - startX) * lift).roundToInt()
                val mugY = ((bodyBottom - 10) + ((mouthY + 6) - (bodyBottom - 10)) * lift).roundToInt() + sip
                val sf = if ((vfxTime * 3.5f).toInt() % 2 == 0) "a" else "b"
                drawSprite(compiled.getProp("propCoffee"), sf, mugX, mugY)
                drawSprite(compiled.getProp("propSmallPaw"), "a", mugX - coffeeSign * 8, mugY + 2)
            }
            IdleSceneKind.WaveHello -> {
                val wfs = arrayOf("a", "b", "c", "b")
                val wf = wfs[((vfxTime * 8f).toInt()) and 3]
                val pawX = if (sideSign > 0) bodyRight + 10 else bodyLeft - 10
                val pawY = cy + 8
                drawSprite(compiled.getProp("propWavePaw"), wf, pawX, pawY)
                if (wf == "a" || wf == "c") {
                    val mx = if (wf == "a") pawX - 11 else pawX + 9
                    fillRect(mx, pawY - 16, 2, 2, argb(0x7d, 0xd3, 0xfc, 230))
                    fillRect(mx + if (wf == "a") -2 else 2, pawY - 12, 2, 2, argb(0xba, 0xe6, 0xfd, 191))
                }
            }
            IdleSceneKind.Juggling -> {
                val pawOffX = (bodyHalfW + 6).coerceIn(24, 48)
                val pawBaseY = bodyBottom - 6
                val balls = arrayOf(
                    Triple(argb(0xf4, 0x3f, 0x5e), argb(0xfd, 0xa4, 0xaf), 0f),
                    Triple(argb(0xfb, 0xbf, 0x24), argb(0xfe, 0xf0, 0x8a), 1f / 3f),
                    Triple(argb(0x38, 0xbd, 0xf8), argb(0xba, 0xe6, 0xfd), 2f / 3f),
                )
                var pawLB = 0
                var pawRB = 0
                val peakH = max(36, bodyBottom - baseBodyTop + 14).toFloat()
                for ((col, hi, phase) in balls) {
                    val u = ((vfxTime * 1.55f + phase) % 1f + 1f) % 1f
                    val goingR = u < 0.5f
                    val t = if (goingR) u * 2f else (u - 0.5f) * 2f
                    val x0 = (if (goingR) cx - pawOffX else cx + pawOffX).toFloat()
                    val x1 = (if (goingR) cx + pawOffX else cx - pawOffX).toFloat()
                    val bx = (x0 + (x1 - x0) * t).roundToInt()
                    val arc = 4f * t * (1f - t)
                    val by = max(8, ((pawBaseY - 6) - arc * peakH).roundToInt())
                    drawPixelBall(bx, by, col, hi)
                    if (t < 0.14f || t > 0.86f) {
                        if ((goingR && t < 0.14f) || (!goingR && t > 0.86f)) pawLB = -3 else pawRB = -3
                    }
                }
                val paw = compiled.getProp("propSmallPaw")
                drawSprite(paw, "a", cx - pawOffX, pawBaseY + pawLB)
                drawSprite(paw, "a", cx + pawOffX, pawBaseY + pawRB)
            }
            IdleSceneKind.ButterflyChase -> {
                state.butterflyPos?.let { bp ->
                    val bx = bp[0]
                    val by = bp[1]
                    val ff = if ((vfxTime * 9f).toInt() % 2 == 0) "a" else "b"
                    fillRect(bx - 6, by + 4, 2, 2, argb(0xfd, 0xe0, 0x47, 140))
                    fillRect(bx - 12, by + 6, 2, 2, argb(0x7d, 0xd3, 0xfc, 90))
                    drawSprite(compiled.getProp("propButterfly"), ff, bx, by)
                }
            }
            IdleSceneKind.ReadingChill -> {
                val pf = if ((vfxTime * 1.4f).toInt() % 2 == 0) "a" else "b"
                drawSprite(compiled.getProp("propBook"), pf, cx, bodyBottom - 1)
                val paw = compiled.getProp("propSmallPaw")
                drawSprite(paw, "a", cx - 18, bodyBottom + 1)
                drawSprite(paw, "a", cx + 18, bodyBottom + 1)
            }
            IdleSceneKind.GamingHandheld -> {
                val hf = if ((vfxTime * 6.5f).toInt() % 2 == 0) "a" else "b"
                drawSprite(compiled.getProp("propHandheld"), hf, cx, bodyBottom - 3)
            }
            else -> {}
        }

        // 5.8 Mood VFX
        if (state.mood == CompanionMood.Angry) {
            val pulse = if (sin(vfxTime * 14.0) > 0.0) 1 else 0
            val vx = if (sideSign > 0) bodyRight - 4 else bodyLeft + 4
            val vy = bodyTop + 6
            val col = argb(0xef, 0x44, 0x44)
            val hi = argb(0xfc, 0xa5, 0xa5)
            val pts = arrayOf(
                Triple(vx - 4 - pulse, vy - 2, col),
                Triple(vx - 2, vy - 4 - pulse, col),
                Triple(vx - 2, vy - 2, hi),
                Triple(vx + 2 + pulse, vy - 2, col),
                Triple(vx + 2, vy - 4 - pulse, col),
                Triple(vx - 4 - pulse, vy + 2, col),
                Triple(vx - 2, vy + 4 + pulse, col),
                Triple(vx + 2 + pulse, vy + 2, col),
                Triple(vx + 2, vy + 4 + pulse, col),
            )
            for ((x, y, c) in pts) fillRect(x, y, 2, 2, c)
            for (i in 0..1) {
                val side = if (i == 0) -1 else 1
                val tp = ((vfxTime * 1.45f + i * 0.5f) % 1f + 1f) % 1f
                val ex = if (side < 0) bodyLeft + 4 else bodyRight - 4
                val px0 = ex + side * (tp * 12f).roundToInt()
                val py0 = bodyTop + 4 - (tp * 20f).roundToInt()
                val a = (sin(tp * PI) * 0.85).toFloat()
                fillRect(px0 - 2, py0, 4, 4, withAlpha(argb(0xf8, 0xfa, 0xfc), a))
                fillRect(px0 + 2, py0 - 2, 3, 3, withAlpha(argb(0xe2, 0xe8, 0xf0), a * 0.85f))
            }
        }

        if (state.mood == CompanionMood.Dizzy) {
            val orbitRx = (bodyHalfW - 4).coerceIn(24, 36).toFloat()
            for (i in 0..2) {
                val ang = vfxTime * 4.2 + i * (2.0 * PI / 3.0)
                val sx = (cx + cos(ang) * orbitRx).roundToInt()
                val sy = ((bodyTop - 4) + sin(ang) * 7.0).roundToInt()
                val a = (0.55 + (sin(ang) + 1.0) * 0.22).toFloat()
                val c = if (i == 1) argb(0x38, 0xbd, 0xf8) else argb(0xfb, 0xbf, 0x24)
                drawTinyStar(sx, sy, withAlpha(c, a))
            }
        }

        if (state.mood == CompanionMood.Sleepy) {
            val breath = ((sin(vfxTime * 2.1) + 1.0) * 0.5).toFloat()
            val r = (4f + breath * 4f).roundToInt()
            val bx = mouthX + sideSign * 8
            val by = mouthY + 2
            val innerR2 = max(0f, r - 1.5f).let { it * it }
            for (dy in -r..r) {
                for (dx in -r..r) {
                    val d2 = (dx * dx + dy * dy).toFloat()
                    if (d2 <= r * r) {
                        val c = if (d2 >= innerR2) argb(0x7d, 0xd3, 0xfc, 217) else argb(0xe0, 0xf2, 0xfe, 87)
                        blendPx(bx + dx, by + dy, c)
                    }
                }
            }
            fillRect(bx - (r * 0.45f).toInt(), by - (r * 0.45f).toInt(), 2, 2, argb(255, 255, 255, 230))
            for (i in 0..1) {
                val tz = ((vfxTime * 0.42f + i * 0.5f) % 1f + 1f) % 1f
                val baseZx = if (sideSign > 0) bodyRight - 8 else bodyLeft - 2
                val zx = (baseZx + sin(tz * 2.0 * PI) * 5.0 + sideSign * tz * 10.0).roundToInt()
                val zy = ((bodyTop + 2) - tz * 28f).roundToInt()
                val za = (sin(tz * PI) * 0.9).toFloat()
                drawPixelZ(zx, zy, withAlpha(argb(0x93, 0xc5, 0xfd), za))
            }
        }

        if (state.mood == CompanionMood.Heart || state.pettingLevel > 0.25f) {
            for (i in 0..2) {
                val th = ((vfxTime * 0.95f + i * 0.33f) % 1f + 1f) % 1f
                val hx = (cx + (i - 1) * 32f + sin(th * 2.0 * PI + i) * 5.0).roundToInt()
                val hy = ((bodyTop + 4) - th * 24f).roundToInt()
                val ha = (sin(th * PI) * max(0.75f, state.pettingLevel)).toFloat()
                if (i == 1) drawTinyStar(hx, hy, withAlpha(argb(0xfd, 0xe0, 0x47), ha))
                else drawTinyHeart(hx, hy, withAlpha(argb(0xff, 0x5c, 0x93), ha))
            }
        }

        if (state.mood == CompanionMood.Excited || state.mood == CompanionMood.Wink) {
            val ts = vfxTime * 3.4
            val s1 = ((sin(ts) + 1.0) * 0.5).toFloat()
            val s2 = ((sin(ts + 2.1) + 1.0) * 0.5).toFloat()
            drawTinyStar(cx - bodyHalfW + 4, bodyTop + 2, withAlpha(argb(0xfd, 0xe0, 0x47), 0.35f + s1 * 0.65f))
            drawTinyStar(cx + bodyHalfW - 4, bodyTop - 2, withAlpha(argb(0x7d, 0xd3, 0xfc), 0.35f + s2 * 0.65f))
        }

        // 7. 5-bar pixel equalizer when music is playing
        val maxBand = state.audioBands.maxOrNull() ?: 0f
        if (maxBand > 0.03f) {
            val barW = 4
            val barGap = 2
            val totalW = 5 * barW + 4 * barGap
            val startX = cx - totalW / 2
            val baseY = min(STAGE_H - 4, baseBodyBottom + 8)
            val eqColors = intArrayOf(
                argb(0x38, 0xbd, 0xf8, 235),
                argb(0x60, 0xa5, 0xfa, 235),
                argb(0x81, 0x8c, 0xf8, 235),
                argb(0xc0, 0x84, 0xfc, 235),
                argb(0xf4, 0x72, 0xb6, 235),
            )
            for (i in 0 until 5) {
                val h = (state.audioBands[i] * 14f).roundToInt().coerceIn(2, 14)
                fillRect(startX + i * (barW + barGap), baseY - h + 1, barW, h, eqColors[i])
            }
        }
    }

    private fun pickEyeFrames(eyes: EyesConfig, mood: CompanionMood, blinkStage: Int): Pair<String, String> {
        fun pick(vararg cands: String): String {
            for (c in cands) if (eyes.frames.containsKey(c)) return c
            return "open"
        }
        if (blinkStage == 2) return pick("shut", "half", "open").let { it to it }
        if (blinkStage == 1) return pick("half", "drowsy", "lid30", "shut", "open").let { it to it }
        return when (mood) {
            CompanionMood.Happy -> pick("happy", "star", "open").let { it to it }
            CompanionMood.Excited -> pick("star", "star2", "wide", "happy", "open").let { it to it }
            CompanionMood.Heart -> pick("heart", "heart2", "happy", "open").let { it to it }
            CompanionMood.Surprised -> pick("wide", "star", "open").let { it to it }
            CompanionMood.Angry -> pick("angry", "strain", "half", "open").let { it to it }
            CompanionMood.Sad -> pick("sad", "worried", "drowsy", "half", "open").let { it to it }
            CompanionMood.Bored -> pick("bored", "drowsy", "half", "open").let { it to it }
            CompanionMood.Thinking -> pick("think", "suspicious", "half", "open").let { it to it }
            CompanionMood.Focus -> pick("focus", "squint", "lid30", "half", "open").let { it to it }
            CompanionMood.Suspicious -> pick("suspicious", "squint", "half", "open").let { it to it }
            CompanionMood.Smug -> pick("lid30", "half", "happy", "open").let { it to it }
            CompanionMood.Glitch -> pick("glitch", "spiral", "wide", "open").let { it to it }
            CompanionMood.Dizzy -> pick("spiral", "glitch", "wide", "open").let { it to it }
            CompanionMood.Wink -> "open" to pick("happy", "shut", "half", "open")
            CompanionMood.Yawn, CompanionMood.Sleepy -> pick("sleepy", "shut", "drowsy", "half", "open").let { it to it }
            CompanionMood.Talking, CompanionMood.Neutral -> "open" to "open"
        }
    }

    private fun pickBodyFrame(fb: CompiledSprite?, hint: String): String {
        if (fb == null) return "base"
        if (fb.frames.containsKey(hint)) return hint
        if ((hint == "angry" || hint == "happy") && fb.frames.containsKey("bounce")) return "bounce"
        if ((hint == "bounce" || hint == "sleep") && fb.frames.containsKey("idle2")) return "idle2"
        return if (fb.frames.containsKey("base")) "base" else fb.firstFrame
    }

    private fun pickMouthFrame(m: CompiledSprite?, mood: CompanionMood, talkPhase: Int): String {
        if (m == null) return "neutral"
        fun pick(vararg cands: String): String {
            for (c in cands) if (m.frames.containsKey(c)) return c
            return m.firstFrame
        }
        if (talkPhase > 0) {
            if (talkPhase == 1 && m.frames.containsKey("talkA")) return "talkA"
            if (talkPhase == 2 && m.frames.containsKey("talkB")) return "talkB"
            if (m.frames.containsKey("o")) return "o"
        }
        return when (mood) {
            CompanionMood.Happy, CompanionMood.Wink -> pick("happy", "grin", "neutral")
            CompanionMood.Excited, CompanionMood.Heart -> pick("grin", "happy", "neutral")
            CompanionMood.Surprised -> pick("o", "small", "neutral")
            CompanionMood.Angry -> pick("frown", "flat", "neutral")
            CompanionMood.Sad -> pick("sad", "frown", "worried", "flat", "neutral")
            CompanionMood.Bored -> pick("flat", "hmm", "neutral")
            CompanionMood.Thinking -> pick("hmm", "small", "flat", "neutral")
            CompanionMood.Focus, CompanionMood.Suspicious -> pick("flat", "small", "neutral")
            CompanionMood.Smug -> pick("whistle", "happy", "flat", "neutral")
            CompanionMood.Dizzy, CompanionMood.Glitch -> pick("dizzy", "o", "small", "neutral")
            CompanionMood.Yawn -> pick("yawn", "o", "talkA", "small", "neutral")
            CompanionMood.Sleepy -> pick("asleep", "small", "flat", "neutral")
            else -> pick("neutral")
        }
    }

    private fun drawAlignedGlasses(eyeL: CompiledSprite, eyeR: CompiledSprite, eyeLx: Int, eyeRx: Int, eyeY: Int, mode: String) {
        val pad = 2
        val lx0 = eyeLx - eyeL.anchorX - pad
        val ly0 = eyeY - eyeL.anchorY - pad
        val lx1 = lx0 + eyeL.width + pad * 2 - 1
        val ly1 = ly0 + eyeL.height + pad * 2 - 1
        val rx0 = eyeRx - eyeR.anchorX - pad
        val ry0 = eyeY - eyeR.anchorY - pad
        val rx1 = rx0 + eyeR.width + pad * 2 - 1
        val ry1 = ry0 + eyeR.height + pad * 2 - 1

        val frameOuter = argb(0x11, 0x18, 0x27)
        val frameInner = if (mode == "3d") argb(0xf8, 0xfa, 0xfc) else argb(0x11, 0x18, 0x27)

        if (mode == "deal") {
            for (r in arrayOf(intArrayOf(lx0, ly0, lx1, ly1), intArrayOf(rx0, ry0, rx1, ry1))) {
                fillRect(r[0], r[1], r[2] - r[0] + 1, r[3] - r[1] + 1, argb(0x0b, 0x0f, 0x19))
                for (i in 0..5) {
                    blendPx(r[0] + 4 + i, r[1] + 2 + i, argb(255, 255, 255))
                    blendPx(r[0] + 5 + i, r[1] + 2 + i, argb(255, 255, 255))
                    blendPx(r[0] + 10 + i, r[1] + 2 + i, argb(0xe2, 0xe8, 0xf0))
                }
            }
        } else {
            fun drawLens(x0: Int, y0: Int, x1: Int, y1: Int, tint: Int) {
                fillRect(x0 + 2, y0 + 2, max(0, x1 - x0 - 3), max(0, y1 - y0 - 3), tint)
                for (x in (x0 + 1) until x1) {
                    blendPx(x, y0, frameOuter); blendPx(x, y0 + 1, frameInner)
                    blendPx(x, y1, frameOuter); blendPx(x, y1 - 1, frameInner)
                }
                for (y in (y0 + 1) until y1) {
                    blendPx(x0, y, frameOuter); blendPx(x0 + 1, y, frameInner)
                    blendPx(x1, y, frameOuter); blendPx(x1 - 1, y, frameInner)
                }
            }
            drawLens(lx0, ly0, lx1, ly1, argb(0xef, 0x44, 0x44, 82))
            drawLens(rx0, ry0, rx1, ry1, argb(0x22, 0xd3, 0xee, 82))
        }
        val bridgeY = (ly0 + ly1) / 2 - 2
        for (x in (lx1 + 1) until rx0) {
            blendPx(x, bridgeY - 1, frameOuter)
            blendPx(x, bridgeY, frameInner)
            blendPx(x, bridgeY + 1, frameOuter)
        }
    }

    private fun drawTinyHeart(cx0: Int, cy0: Int, col: Int) {
        val pts = arrayOf(
            -2 to -1, -1 to -1, 1 to -1, 2 to -1,
            -3 to 0, -2 to 0, -1 to 0, 0 to 0, 1 to 0, 2 to 0, 3 to 0,
            -2 to 1, -1 to 1, 0 to 1, 1 to 1, 2 to 1,
            -1 to 2, 0 to 2, 1 to 2, 0 to 3,
        )
        for ((dx, dy) in pts) blendPx(cx0 + dx, cy0 + dy, col)
    }

    private fun drawTinyStar(cx0: Int, cy0: Int, col: Int) {
        fillRect(cx0 - 1, cy0 - 1, 3, 3, col)
        for ((dx, dy) in arrayOf(0 to -3, 0 to -2, 0 to 2, 0 to 3, -3 to 0, -2 to 0, 2 to 0, 3 to 0)) {
            blendPx(cx0 + dx, cy0 + dy, col)
        }
        blendPx(cx0, cy0, argb(255, 255, 255, (col ushr 24) and 0xFF))
    }

    private fun drawPixelBall(cx0: Int, cy0: Int, col: Int, hi: Int) {
        val rows = arrayOf("..kkkk..", ".khhcck.", "khccccck", "kcccccck", "kcccccck", ".kcccck.", "..kkkk..")
        val ink = argb(0x11, 0x18, 0x27)
        for (r in rows.indices) {
            for (c in rows[r].indices) {
                val p = when (rows[r][c]) {
                    'k' -> ink
                    'h' -> hi
                    'c' -> col
                    else -> continue
                }
                blendPx(cx0 + c - 4, cy0 + r - 3, p)
            }
        }
    }

    private fun drawPixelZ(cx0: Int, cy0: Int, col: Int) {
        val rows = arrayOf("11111", "...1.", "..1..", ".1...", "11111")
        for (r in rows.indices) {
            for (c in rows[r].indices) {
                if (rows[r][c] == '1') fillRect(cx0 + c * 2, cy0 + r * 2, 2, 2, col)
            }
        }
    }
}
