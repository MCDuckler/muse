package dance.duckduck.wetowl.ui

import kotlinx.coroutines.flow.first
import android.graphics.BlurMaskFilter
import android.graphics.LinearGradient
import android.graphics.Paint
import android.graphics.Path
import android.graphics.RadialGradient
import android.graphics.RectF
import android.graphics.Shader
import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.animation.core.tween
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.size
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableFloatStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.runtime.withFrameNanos
import androidx.compose.ui.Modifier
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.graphics.drawscope.drawIntoCanvas
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.graphics.nativeCanvas
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.unit.Dp
import coil3.compose.AsyncImage
import dance.duckduck.wetowl.core.Track
import kotlin.math.PI
import kotlin.math.acos
import kotlin.math.atan2
import kotlin.math.cos
import kotlin.math.hypot
import kotlin.math.max
import kotlin.math.sign
import kotlin.math.sin

/*
 * The record on the deck: the disc the house draws from the cover, turning while the
 * song plays, and the tonearm on it — swung aside while it is stopped, down on the
 * record while it plays, its needle travelling inwards as the song goes. A port of
 * app/lib/src/ui/record_stage.dart (Disc, Deck), stage/arm_geometry.dart and
 * stage/classic_arm.dart; the arm is Flutter's "classic", drawn the same way.
 */

/** How much of the record's face its label covers, as a fraction of its radius. */
const val DISC_LABEL = 0.31f

/** One turn at 33⅓: a record turns at the speed a record turns. */
private const val TURN_MS = 1800f

/**
 * The disc, turning while [playing]. The picture is the house's (a label printed from
 * the cover, the grooves round it); a song with no cover gets a plain pressing in its
 * own colour instead.
 */
@Composable
fun SpinningDisc(t: Track, size: Dp, playing: Boolean, modifier: Modifier = Modifier) {
    val store = LocalStore.current
    var angle by remember { mutableFloatStateOf(0f) }
    // Held still in Battery Saver or with animations off (see rememberStillness): the
    // record stays on the deck, only the turning — a redraw every frame — stops.
    val still = rememberStillness()
    val power by androidx.compose.runtime.rememberUpdatedState(playing && !still)
    // A motor, as Flutter's deck has: up to 33⅓ in about half a second when switched on,
    // coasting down to a stop when switched off, rather than starting and stopping dead.
    LaunchedEffect(Unit) {
        var speed = if (playing && !still) 1f else 0f
        var last = 0L
        while (true) {
            if (!power && speed < 0.004f) {
                speed = 0f; last = 0L
                androidx.compose.runtime.snapshotFlow { power }.first { it }
            }
            withFrameNanos { now ->
                val dt = if (last == 0L) 0f else ((now - last) / 1e9f).coerceAtMost(0.05f)
                last = now
                val tau = if (power) 0.38f else 0.75f
                speed += ((if (power) 1f else 0f) - speed) * (1f - kotlin.math.exp(-dt / tau))
                angle = (angle + 360f * speed * dt * 1000f / TURN_MS) % 360f
            }
        }
    }
    val url = store.api.discUrl(t)
    Box(modifier.size(size).graphicsLayer { rotationZ = angle; shape = androidx.compose.foundation.shape.CircleShape; clip = true }) {
        if (url != null) AsyncImage(url, null, Modifier.size(size), contentScale = ContentScale.Fit)
        else PlainPressing(t, size)
    }
}

/** A record with no picture for its label: black vinyl, the bands of a side, a label in its own colour. */
@Composable
private fun PlainPressing(t: Track, size: Dp) {
    val ink = parseHex(t.coverColor) ?: Color(0xFF8A6F5A)
    Canvas(Modifier.size(size)) {
        val c = center
        val r = this.size.minDimension / 2
        drawCircle(Color(0xFF131211), r, c)
        val inner = r * (DISC_LABEL + 0.07f)
        val outer = r * 0.96f
        for (i in 0 until 46) {
            val at = inner + (outer - inner) * i / 45f
            val gap = i % 12 == 11
            drawCircle(if (gap) Color.Black.copy(alpha = 0.55f) else Color.White.copy(alpha = if (i % 2 == 0) 0.05f else 0.025f),
                at, c, style = Stroke(max(0.6f, r * if (gap) 0.008f else 0.003f)))
        }
        val lr = r * DISC_LABEL
        drawCircle(ink, lr, c)
        drawCircle(Color.Black.copy(alpha = 0.35f), lr * 0.86f, c, style = Stroke(max(1f, lr * 0.03f)))
        drawRect(Color.Black.copy(alpha = 0.45f), Offset(c.x - lr * 0.45f, c.y - lr * 0.565f),
            androidx.compose.ui.geometry.Size(lr * 0.9f, lr * 0.13f))
        drawCircle(Color(0xFF0A0A0A), max(1.5f, r * 0.022f), c)
    }
}

/**
 * The tonearm over a record of [size], drawn in a box the record's own size. [landed]
 * 0 is swung aside on its rest, 1 down on the record; [groove] 0 to 1 is how far
 * through the side the song is.
 */
@Composable
fun Tonearm(size: Dp, landed: Float, groove: () -> Float, modifier: Modifier = Modifier) {
    Canvas(modifier.size(size)) {
        val g = ArmGeometry(this.size.width, this.size.height, this.size.minDimension / 2)
        // The groove read here, as it is drawn: the needle creeps in without recomposing anything.
        drawIntoCanvas { paintClassicArm(it.nativeCanvas, g, g.angle(landed, groove().coerceIn(0f, 1f))) }
    }
}

/** When the arm comes down, as a share of the record's own journey out: only as it settles. */
fun lowering(out: Float): Float {
    val u = ((out - 0.8f) / 0.2f).coerceIn(0f, 1f)
    return 1f - (1f - u) * (1f - u) * (1f - u)
}

/** Where everything about the arm is: its post, its length, the angle that puts the needle on a groove. */
class ArmGeometry(w: Float, h: Float, val radius: Float, drop: Float = 0f, val label: Float = DISC_LABEL) {
    val middle = Offset(w / 2, h / 2 + drop)
    val pivot = middle + Offset(radius * 0.91f, -radius * 0.90f)
    val length = radius * 1.27f
    private val base: Float
    private val side: Float

    init {
        val reference = middle + Offset(-radius * 0.12f, -radius * 0.72f)
        val toMiddle = middle - pivot
        base = atan2(toMiddle.y, toMiddle.x)
        val towards = reference - pivot
        side = if (wrap(atan2(towards.y, towards.x) - base) >= 0) 1f else -1f
    }

    private val outer get() = radius * 0.86f
    private val inner get() = (radius * (label + 0.07f)).coerceIn(radius * 0.24f, outer)

    private fun relFor(r: Float): Float {
        val d = (middle - pivot).getDistance()
        val c = ((length * length + d * d - r * r) / (2 * length * d)).coerceIn(-1f, 1f)
        return side * acos(c)
    }

    private fun relAt(g: Float) = relFor(outer + (inner - outer) * g.coerceIn(0f, 1f))
    private val relParked get() = relFor(radius * 1.05f)

    fun angle(landed: Float, groove: Float): Float {
        val l = landed.coerceIn(0f, 1f)
        return base + relParked + (relAt(groove) - relParked) * l
    }

    companion object {
        fun wrap(a: Float): Float {
            var x = a
            while (x > PI) x -= (2 * PI).toFloat()
            while (x < -PI) x += (2 * PI).toFloat()
            return x
        }
    }
}

private const val TUBE = 0xFF17171A.toInt()
private const val TUBE_UNDER = 0xFF09090B.toInt()
private const val SHELL = 0xFF2C2D31.toInt()
private const val SHELL_DARK = 0xFF1C1D20.toInt()
private const val HOLE = 0xFF0A0A0C.toInt()
private const val SCREW_LIT = 0xFF7A7D84.toInt()
private const val BLOCK = 0xFF26272B.toInt()
private const val BLOCK_DARK = 0xFF121214.toInt()
private const val WEIGHT = 0xFF3B3D42.toInt()
private const val WEIGHT_LIT = 0xFF6C6F76.toInt()
private const val WEIGHT_DARK = 0xFF0F1012.toInt()
private const val SILVER = 0xFFC3C7CE.toInt()
private const val SILVER_DARK = 0xFF7B7F87.toInt()

private fun argb(a: Int, rgb: Int) = (a shl 24) or (rgb and 0xFFFFFF)

/** The classic arm: a black tube on a block, a turned counterweight, a silver cap, a headshell. */
fun paintClassicArm(canvas: android.graphics.Canvas, g: ArmGeometry, angle: Float) {
    val r = g.radius
    val length = g.length
    val tubeWide = r * 0.074f
    val tubeNarrow = r * 0.062f
    val headLength = r * 0.36f
    val headWidth = r * 0.15f
    val blockLong = r * 0.21f
    val blockWide = r * 0.17f

    // Which side of the arm the record is, in the arm's own frame.
    val v = g.middle - g.pivot
    val localY = v.x * sin(-angle) + v.y * cos(-angle)
    val away = if (localY >= 0) 1f else -1f
    val offsetAngle = 0.46f
    val fx = cos(away * offsetAngle)
    val fy = sin(away * offsetAngle)
    val headCx = length - fx * headLength * 0.10f
    val headCy = 0f - fy * headLength * 0.10f
    val headRearX = headCx - fx * headLength * 0.5f
    val headRearY = headCy - fy * headLength * 0.5f
    val collarX = headRearX - fx * r * 0.030f
    val collarY = headRearY - fy * r * 0.030f

    val startX = blockLong * 0.42f
    val reach = hypot(collarX - startX, collarY)
    val tube = Path().apply {
        moveTo(startX, 0f)
        cubicTo(startX + reach * 0.40f, 0f, collarX - fx * reach * 0.36f, collarY - fy * reach * 0.36f, collarX, collarY)
    }

    // The lamp is up and to the left of the screen, whichever way the arm points.
    val lsx = -0.55f
    val lsy = -0.83f
    val lightX = lsx * cos(-angle) - lsy * sin(-angle)
    val lightY = lsx * sin(-angle) + lsy * cos(-angle)
    val headAngle = Math.toDegrees(atan2(fy, fx).toDouble()).toFloat()
    val deg = Math.toDegrees(angle.toDouble()).toFloat()
    val headRect = RectF(-headLength / 2, -headWidth / 2, headLength / 2, headWidth / 2)
    val headCorner = headWidth * 0.22f

    fun inHead(draw: () -> Unit) {
        canvas.save(); canvas.translate(headCx, headCy); canvas.rotate(headAngle); draw(); canvas.restore()
    }

    // Its shadow on the record.
    val shadow = Paint(Paint.ANTI_ALIAS_FLAG).apply {
        color = argb((0.42f * 255).toInt(), 0)
        maskFilter = BlurMaskFilter(max(0.5f, r * 0.014f), BlurMaskFilter.Blur.NORMAL)
    }
    canvas.save()
    canvas.translate(g.pivot.x + r * 0.022f, g.pivot.y + r * 0.034f)
    canvas.rotate(deg)
    canvas.drawPath(tube, Paint(shadow).apply { style = Paint.Style.STROKE; strokeWidth = tubeWide; strokeCap = Paint.Cap.ROUND })
    inHead { canvas.drawRoundRect(headRect, headCorner, headCorner, shadow) }
    canvas.drawRoundRect(RectF(-r * 0.40f, -r * 0.075f, blockLong / 2, r * 0.075f), r * 0.04f, r * 0.04f, shadow)
    canvas.restore()

    canvas.save()
    canvas.translate(g.pivot.x, g.pivot.y)
    canvas.rotate(deg)

    // The counterweight, on its stub.
    val weight = RectF(-r * 0.40f, -r * 0.075f, -r * 0.13f, r * 0.075f)
    canvas.drawRect(RectF(-r * 0.14f, -r * 0.022f, 0f, r * 0.022f), Paint(Paint.ANTI_ALIAS_FLAG).apply { color = TUBE })
    canvas.drawRoundRect(weight, r * 0.018f, r * 0.018f, Paint(Paint.ANTI_ALIAS_FLAG).apply {
        shader = LinearGradient(0f, weight.top, 0f, weight.bottom,
            intArrayOf(WEIGHT_DARK, if (lightY < 0) WEIGHT_LIT else WEIGHT, WEIGHT, WEIGHT_DARK),
            if (lightY < 0) floatArrayOf(0f, 0.22f, 0.55f, 1f) else floatArrayOf(0f, 0.45f, 0.78f, 1f), Shader.TileMode.CLAMP)
    })
    val knurl = Paint(Paint.ANTI_ALIAS_FLAG).apply { color = argb(0x66, 0); strokeWidth = r * 0.004f }
    for (i in 0 until 4) {
        val x = weight.left + r * 0.035f + i * r * 0.012f
        canvas.drawLine(x, weight.top + r * 0.006f, x, weight.bottom - r * 0.006f, knurl)
    }
    canvas.drawRoundRect(RectF(weight.left, weight.top, weight.left + r * 0.018f, weight.bottom), r * 0.009f, r * 0.009f,
        Paint(Paint.ANTI_ALIAS_FLAG).apply { color = 0xFF55585E.toInt() })

    // The block the arm sits in.
    val block = RectF(-blockLong / 2, -blockWide / 2, blockLong / 2, blockWide / 2)
    canvas.drawRoundRect(block, r * 0.03f, r * 0.03f, Paint(Paint.ANTI_ALIAS_FLAG).apply {
        shader = LinearGradient(-blockLong / 2 * sign(lightX), -blockWide / 2 * sign(lightY),
            blockLong / 2 * sign(lightX), blockWide / 2 * sign(lightY),
            intArrayOf(0xFF3A3B40.toInt(), BLOCK, BLOCK_DARK), floatArrayOf(0f, 0.35f, 1f), Shader.TileMode.CLAMP)
    })
    val inset = r * 0.006f
    canvas.drawRoundRect(RectF(block.left + inset, block.top + inset, block.right - inset, block.bottom - inset),
        r * 0.025f, r * 0.025f, Paint(Paint.ANTI_ALIAS_FLAG).apply {
            style = Paint.Style.STROKE; strokeWidth = r * 0.004f; color = argb(0x22, 0xFFFFFF)
        })

    // The tube: dark under, its colour, and a lit line along the side the lamp is on.
    fun stroke(c: Int, w: Float) = Paint(Paint.ANTI_ALIAS_FLAG).apply {
        color = c; style = Paint.Style.STROKE; strokeWidth = w; strokeCap = Paint.Cap.ROUND
    }
    canvas.drawPath(tube, stroke(TUBE_UNDER, tubeWide))
    canvas.drawPath(tube, stroke(TUBE, tubeWide * 0.78f))
    canvas.save()
    canvas.translate(lightX * tubeWide * 0.20f, lightY * tubeWide * 0.20f)
    canvas.drawPath(tube, stroke(argb(0x33, 0xFFFFFF), tubeWide * 0.30f))
    canvas.drawPath(tube, stroke(argb(0x2E, 0xFFFFFF), tubeWide * 0.10f))
    canvas.restore()

    // The collar between tube and shell.
    canvas.drawLine(collarX - fx * r * 0.004f, collarY - fy * r * 0.004f, headRearX + fx * r * 0.004f, headRearY + fy * r * 0.004f,
        stroke(SHELL_DARK, tubeNarrow * 1.25f).apply { strokeCap = Paint.Cap.BUTT })

    // The headshell: slots, the screws of the cartridge, and the finger lift.
    inHead {
        canvas.drawRoundRect(headRect, headCorner, headCorner, Paint(Paint.ANTI_ALIAS_FLAG).apply {
            shader = LinearGradient(0f, -headWidth / 2, 0f, headWidth / 2,
                intArrayOf(0xFF3B3C41.toInt(), SHELL, SHELL_DARK), floatArrayOf(0f, 0.35f, 1f), Shader.TileMode.CLAMP)
        })
        val d = r * 0.004f
        canvas.drawRoundRect(RectF(headRect.left + d, headRect.top + d, headRect.right - d, headRect.bottom - d),
            headCorner, headCorner, Paint(Paint.ANTI_ALIAS_FLAG).apply {
                style = Paint.Style.STROKE; strokeWidth = r * 0.004f; color = argb(0x26, 0xFFFFFF)
            })
        for (y in floatArrayOf(-headWidth * 0.20f, headWidth * 0.20f)) {
            val cx = headLength * 0.14f
            val slot = RectF(cx - headLength * 0.17f, y - headWidth * 0.08f, cx + headLength * 0.17f, y + headWidth * 0.08f)
            canvas.drawRoundRect(slot, headWidth * 0.08f, headWidth * 0.08f, Paint(Paint.ANTI_ALIAS_FLAG).apply { color = HOLE })
            canvas.drawLine(slot.left + headWidth * 0.08f, slot.bottom, slot.right - headWidth * 0.08f, slot.bottom,
                Paint(Paint.ANTI_ALIAS_FLAG).apply { color = argb(0x30, 0xFFFFFF); strokeWidth = r * 0.003f })
        }
        for (i in -1..1) {
            val cx = -headLength * 0.22f
            val cy = i * headWidth * 0.26f
            canvas.drawCircle(cx, cy, headWidth * 0.075f, Paint(Paint.ANTI_ALIAS_FLAG).apply { color = HOLE })
            canvas.drawCircle(cx - headWidth * 0.018f, cy - headWidth * 0.018f, headWidth * 0.028f,
                Paint(Paint.ANTI_ALIAS_FLAG).apply { color = SCREW_LIT })
        }
        val top = if (away < 0) -headWidth * 0.86f else headWidth * 0.44f
        val tab = RectF(headLength * 0.30f, top, headLength * 0.46f, top + headWidth * 0.42f)
        canvas.drawRoundRect(tab, headWidth * 0.12f, headWidth * 0.12f, Paint(Paint.ANTI_ALIAS_FLAG).apply { color = SHELL })
        canvas.drawRoundRect(tab, headWidth * 0.12f, headWidth * 0.12f, Paint(Paint.ANTI_ALIAS_FLAG).apply {
            style = Paint.Style.STROKE; strokeWidth = r * 0.004f; color = argb(0x22, 0xFFFFFF)
        })
    }
    canvas.restore()

    // The silver cap on the post.
    canvas.drawCircle(g.pivot.x, g.pivot.y, r * 0.046f, Paint(Paint.ANTI_ALIAS_FLAG).apply {
        shader = RadialGradient(g.pivot.x - r * 0.015f, g.pivot.y - r * 0.015f, r * 0.06f,
            intArrayOf(SILVER, SILVER_DARK), null, Shader.TileMode.CLAMP)
    })
    canvas.drawCircle(g.pivot.x, g.pivot.y, r * 0.016f, Paint(Paint.ANTI_ALIAS_FLAG).apply { color = BLOCK_DARK })
}

/**
 * The light on the record: two lamps caught in the grooves between the label and the
 * edge, and a bright line along the rim where it faces them. It does not turn with the
 * record, which is what makes the record look like it is turning under a light. A port
 * of Flutter's RecordLight, without the room's coloured lamps.
 */
@Composable
fun RecordLight(size: Dp, modifier: Modifier = Modifier) {
    Canvas(modifier.size(size)) {
        drawIntoCanvas { paintRecordLight(it.nativeCanvas, this.size.width / 2, this.size.height / 2, this.size.minDimension / 2) }
    }
}

private fun paintRecordLight(canvas: android.graphics.Canvas, cx: Float, cy: Float, r: Float, label: Float = DISC_LABEL) {
    // The lamps, as lobes of light round the circle (where, how wide, how bright).
    val lobes = listOf(Triple(0.125f, 0.105f, 0.30f), Triple(0.345f, 0.070f, 0.13f))
    val samples = 96
    val colours = IntArray(samples + 1)
    val stops = FloatArray(samples + 1)
    for (i in 0..samples) {
        val t = i / samples.toFloat()
        var sum = 0f
        for ((at, half, peak) in lobes) {
            var d = kotlin.math.abs(t - at)
            if (d > 0.5f) d = 1 - d
            if (d >= half) continue
            sum += peak * (0.5f + 0.5f * cos(PI.toFloat() * d / half))
        }
        stops[i] = t
        colours[i] = argb((sum.coerceIn(0f, 1f) * 255).toInt(), 0xFFFFFF)
    }
    val start = -2.20f - 0.125f * 2 * PI.toFloat()
    val inner = r * max(label + 0.085f, 0.36f)
    val grooves = Path().apply {
        fillType = Path.FillType.EVEN_ODD
        addCircle(cx, cy, r * 0.992f, Path.Direction.CW)
        addCircle(cx, cy, inner, Path.Direction.CW)
    }
    canvas.drawPath(grooves, Paint(Paint.ANTI_ALIAS_FLAG).apply {
        shader = android.graphics.SweepGradient(cx, cy, colours, stops).also {
            it.setLocalMatrix(android.graphics.Matrix().apply { setRotate(Math.toDegrees(start.toDouble()).toFloat(), cx, cy) })
        }
    })

    // The rim, lit where it faces the lamp: a short bright arc, fading at both ends.
    val rimMiddle = -2.20f
    val rimSweep = 1.6f
    val rimStart = rimMiddle - rimSweep / 2
    val peak = 0.62f
    val width = max(1.2f, r * 0.0075f)
    val share = rimSweep / (2 * PI.toFloat())
    val fs = floatArrayOf(0f, 0.18f, 0.62f, 1f, 0.62f, 0.18f, 0f)
    val at = floatArrayOf(0f, 0.14f, 0.32f, 0.5f, 0.68f, 0.86f, 1f)
    val rimColours = IntArray(fs.size + 1) { i -> if (i < fs.size) argb((peak * fs[i] * 255).toInt(), 0xFFFFFF) else 0 }
    val rimStops = FloatArray(fs.size + 1) { i -> if (i < fs.size) at[i] * share else 1f }
    val ring = RectF(cx - r + 1.2f, cy - r + 1.2f, cx + r - 1.2f, cy + r - 1.2f)
    canvas.drawArc(ring, Math.toDegrees(rimStart.toDouble()).toFloat(), Math.toDegrees(rimSweep.toDouble()).toFloat(), false,
        Paint(Paint.ANTI_ALIAS_FLAG).apply {
            style = Paint.Style.STROKE; strokeWidth = width
            maskFilter = BlurMaskFilter(max(0.3f, width * 0.3f), BlurMaskFilter.Blur.NORMAL)
            shader = android.graphics.SweepGradient(cx, cy, rimColours, rimStops).also {
                it.setLocalMatrix(android.graphics.Matrix().apply { setRotate(Math.toDegrees(rimStart.toDouble()).toFloat(), cx, cy) })
            }
        })
}
