package dance.duckduck.wetowl.ui.theme

import android.graphics.Bitmap
import androidx.compose.material3.ColorScheme
import androidx.compose.ui.graphics.Color
import kotlin.math.atan2
import kotlin.math.cbrt
import kotlin.math.cos
import kotlin.math.hypot
import kotlin.math.max
import kotlin.math.min
import kotlin.math.pow
import kotlin.math.sin

/**
 * The colour a cover is "of", as a person would name it — not its average (which on most
 * covers is a muddy brown) and not simply its commonest pixel (which is usually the black
 * or white ground behind the picture).
 *
 * The cover is read in OKLab, where distances and hues are as the eye sees them. Pixels
 * with next to no colour (greys, black, white) say nothing about the hue and are left out
 * of the vote; the rest vote by hue, each vote weighted by how colourful the pixel is and
 * how far it is from the dark and light ends. The hue circle is smoothed, its peaks found,
 * and each peak scored much as Material You scores wallpaper colours: by the share of the
 * cover it holds, with a bonus for being vivid. The winner's colour is the chroma-weighted
 * mean of the pixels near that hue. A cover with no real colour in it gives a grey seed,
 * so a black-and-white sleeve gives a black-and-white app.
 */
object CoverColor {
    private const val BINS = 72 // 5° each

    data class Seed(val l: Float, val c: Float, val h: Float) {
        val grey: Boolean get() = c < 0.03f
    }

    fun seed(bitmap: Bitmap): Seed {
        val small = if (bitmap.width > 64 || bitmap.height > 64) Bitmap.createScaledBitmap(bitmap, 64, 64, true) else bitmap
        val w = small.width; val h = small.height
        val px = IntArray(w * h)
        small.getPixels(px, 0, w, 0, 0, w, h)
        val votes = FloatArray(BINS)
        val ls = FloatArray(px.size); val cs = FloatArray(px.size); val hs = FloatArray(px.size)
        var all = 0f; var colourful = 0f
        var sumL = 0f; var sumA = 0f; var sumB = 0f
        for ((i, p) in px.withIndex()) {
            if ((p ushr 24) < 128) { cs[i] = -1f; continue }
            val lab = oklab(p)
            val c = hypot(lab[1], lab[2])
            val hue = ((Math.toDegrees(atan2(lab[2], lab[1]).toDouble()) + 360) % 360).toFloat()
            ls[i] = lab[0]; cs[i] = c; hs[i] = hue
            all += 1f; sumL += lab[0]; sumA += lab[1]; sumB += lab[2]
            if (c < 0.035f) continue
            // Vivid counts for more, up to a point; the far dark and light ends count for little.
            val tone = 1f - (2f * (lab[0] - 0.6f)).let { it * it }.coerceIn(0f, 0.85f)
            val weight = min(c, 0.22f) / 0.22f * tone
            votes[(hue / (360f / BINS)).toInt().coerceIn(0, BINS - 1)] += weight
            colourful += 1f
        }
        if (all == 0f) return Seed(0.75f, 0f, 0f)
        // Hardly any colour at all: a grey seed carrying the faint cast the cover has.
        // Only a cover with next to no colour in it at all: any real colour wins over the
        // white or black ground, however much of the cover that ground is.
        if (colourful / all < 0.015f) {
            val hue = ((Math.toDegrees(atan2(sumB, sumA).toDouble()) + 360) % 360).toFloat()
            return Seed(sumL / all, 0.012f, hue)
        }
        // Smoothed round the circle: a peak is a neighbourhood of hues, not one bin.
        val smooth = FloatArray(BINS) { b -> (-3..3).sumOf { d -> (votes[(b + d + BINS) % BINS] * (4 - kotlin.math.abs(d))).toDouble() }.toFloat() }
        val total = smooth.sum().coerceAtLeast(1e-6f)
        var best = -1; var bestScore = -1f
        for (b in 0 until BINS) {
            val v = smooth[b]
            if (v < smooth[(b + 1) % BINS] || v < smooth[(b - 1 + BINS) % BINS]) continue
            val share = v / total
            if (share < 0.01f) continue
            // How vivid the pixels at this hue are, on average.
            val centre = (b + 0.5f) * 360f / BINS
            var cSum = 0f; var n = 0
            for (i in px.indices) if (cs[i] >= 0.035f && hueGap(hs[i], centre) <= 15f) { cSum += cs[i]; n++ }
            val vivid = if (n == 0) 0f else min(cSum / n, 0.2f) / 0.2f
            val score = share * 0.7f + vivid * 0.3f
            if (score > bestScore) { bestScore = score; best = b }
        }
        val centre = (best + 0.5f) * 360f / BINS
        // The hue: the chroma-weighted mean direction of the pixels near the peak.
        var wSum = 0f; var a = 0f; var bb = 0f
        val near = ArrayList<Int>()
        for (i in px.indices) {
            if (cs[i] < 0.035f || hueGap(hs[i], centre) > 15f) continue
            near += i
            val rad = Math.toRadians(hs[i].toDouble())
            wSum += cs[i]; a += (cs[i] * cs[i] * cos(rad)).toFloat(); bb += (cs[i] * cs[i] * sin(rad)).toFloat()
        }
        if (near.isEmpty()) return Seed(0.75f, 0f, centre)
        val hue = ((Math.toDegrees(atan2(bb, a).toDouble()) + 360) % 360).toFloat()
        // How colourful, as the eye takes it: averaging every pixel at the hue (soft edges,
        // shadows, the paler half of a gradient) gave a washed-out version of the cover's
        // colour. What a person names is its strong part, so the chroma is taken high up
        // the spread (the 75th centile), and the lightness from the pixels that strong.
        val sorted = near.map { cs[it] }.sorted()
        val chroma = sorted[((sorted.size - 1) * 0.75f).toInt()]
        val strong = near.filter { cs[it] >= chroma * 0.8f }
        val light = strong.map { ls[it] }.average().toFloat()
        return Seed(light, chroma, hue)
    }

    /**
     * The seed as the app's lit colour: as close to the cover's own as reads well on the dark
     * ground. Lightness is only kept out of the dark (where text on it would be lost) and the
     * glare; chroma is kept as it is. Where the screen cannot show that much colour at that
     * lightness (a deep yellow), it is lightened until it can, rather than greyed.
     */
    fun accent(seed: Seed): Color {
        if (seed.grey) return fromOklch(0.84f, 0.012f, seed.h)
        val c = seed.c.coerceIn(0.05f, 0.26f)
        var l = seed.l.coerceIn(0.66f, 0.88f)
        if (fits(l, c, seed.h) < c * 0.9f) {
            // Too much colour for the screen at this lightness. Only ever lightened, a deep
            // blue went up and up until it was nearly white; instead the lightness (in the
            // range that reads on the dark ground) that keeps the most of it — up for a
            // yellow, down for a blue — and, near enough a tie, the one closer to the cover's.
            val tries = (0..14).map { 0.62f + it * 0.02f }
            val most = tries.maxOf { fits(it, c, seed.h) }
            l = tries.filter { fits(it, c, seed.h) >= most - 0.004f }.minBy { kotlin.math.abs(it - seed.l) }
        }
        return fromOklch(l, c, seed.h)
    }

    /**
     * A whole scheme from the seed, in the way Material You builds one: the primary the
     * cover's colour, the secondary the same hue quietened, the tertiary a hue a sixth of the
     * way round. The grounds, plates and wells are made as every other accent's are, so what
     * is picked (the tab bar's well) stands out from what it sits on just as much.
     */
    fun scheme(seed: Seed): ColorScheme {
        val primary = accent(seed)
        val base = schemeFor(primary)
        val c = if (seed.grey) 0.01f else seed.c.coerceIn(0.05f, 0.26f)
        return base.copy(
            secondary = fromOklch(0.80f, c * 0.4f, seed.h),
            tertiary = fromOklch(0.80f, c * 0.8f, (seed.h + 60f) % 360f),
            tertiaryContainer = androidx.compose.ui.graphics.lerp(base.background, fromOklch(0.75f, c * 0.8f, (seed.h + 60f) % 360f), 0.25f),
        )
    }

    /** The most chroma the screen can show at this lightness and hue, up to [want]. */
    private fun fits(l: Float, want: Float, h: Float): Float {
        var c = want
        repeat(24) { if (toRgb(l, c, h).all { it in -0.0005f..1.0005f }) return c; c *= 0.92f }
        return 0f
    }

    fun pack(s: Seed) = "${s.l},${s.c},${s.h}"
    fun unpack(t: String?): Seed? = t?.split(',')?.mapNotNull { it.toFloatOrNull() }?.takeIf { it.size == 3 }?.let { Seed(it[0], it[1], it[2]) }

    private fun hueGap(a: Float, b: Float): Float { val d = kotlin.math.abs(a - b) % 360f; return min(d, 360f - d) }

    private fun lin(v: Int): Float { val c = v / 255f; return if (c <= 0.04045f) c / 12.92f else ((c + 0.055f) / 1.055f).pow(2.4f) }

    private fun oklab(argb: Int): FloatArray {
        val r = lin((argb shr 16) and 0xFF); val g = lin((argb shr 8) and 0xFF); val b = lin(argb and 0xFF)
        val l = cbrt(0.4122214708f * r + 0.5363325363f * g + 0.0514459929f * b)
        val m = cbrt(0.2119034982f * r + 0.6806995451f * g + 0.1073969566f * b)
        val s = cbrt(0.0883024619f * r + 0.2817188376f * g + 0.6299787005f * b)
        return floatArrayOf(
            0.2104542553f * l + 0.7936177850f * m - 0.0040720468f * s,
            1.9779984951f * l - 2.4285922050f * m + 0.4505937099f * s,
            0.0259040371f * l + 0.7827717662f * m - 0.8086757660f * s,
        )
    }

    /** OKLCH to a colour on screen, the chroma eased off until it fits (rather than clipped, which shifts the hue). */
    fun fromOklch(l: Float, c0: Float, h: Float): Color {
        var c = c0
        repeat(24) {
            val rgb = toRgb(l, c, h)
            if (rgb.all { it in -0.0005f..1.0005f }) return Color(rgb[0].coerceIn(0f, 1f), rgb[1].coerceIn(0f, 1f), rgb[2].coerceIn(0f, 1f))
            c *= 0.88f
        }
        val rgb = toRgb(l, 0f, h)
        return Color(rgb[0].coerceIn(0f, 1f), rgb[1].coerceIn(0f, 1f), rgb[2].coerceIn(0f, 1f))
    }

    private fun toRgb(L: Float, c: Float, h: Float): FloatArray {
        val rad = Math.toRadians(h.toDouble())
        val a = (c * cos(rad)).toFloat(); val b = (c * sin(rad)).toFloat()
        val l = (L + 0.3963377774f * a + 0.2158037573f * b).let { it * it * it }
        val m = (L - 0.1055613458f * a - 0.0638541728f * b).let { it * it * it }
        val s = (L - 0.0894841775f * a - 1.2914855480f * b).let { it * it * it }
        val r = 4.0767416621f * l - 3.3077115913f * m + 0.2309699292f * s
        val g = -1.2684380046f * l + 2.6097574011f * m - 0.3413193965f * s
        val bl = -0.0041960863f * l - 0.7034186147f * m + 1.7076147010f * s
        fun gam(x: Float) = if (x <= 0.0031308f) 12.92f * x else 1.055f * x.pow(1f / 2.4f) - 0.055f
        return floatArrayOf(gam(r), gam(g), gam(bl))
    }

    @Suppress("unused") private fun clamp01(x: Float) = max(0f, min(1f, x))
}
