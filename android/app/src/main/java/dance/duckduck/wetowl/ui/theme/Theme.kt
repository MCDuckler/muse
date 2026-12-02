package dance.duckduck.wetowl.ui.theme

import android.os.Build
import androidx.compose.material3.ColorScheme
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Shapes
import androidx.compose.material3.Typography
import androidx.compose.material3.darkColorScheme
import androidx.compose.material3.dynamicDarkColorScheme
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.setValue
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.Immutable
import androidx.compose.runtime.staticCompositionLocalOf
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.layout.boundsInWindow
import androidx.compose.ui.layout.onGloballyPositioned
import androidx.compose.ui.graphics.compositeOver
import androidx.compose.ui.graphics.lerp
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import dance.duckduck.wetowl.core.Accent

/** The accent, as a colour. */
fun accentColor(a: Accent) = Color(a.argb)

fun schemeFor(accent: Color): ColorScheme {
    // Material You in the dark: a near-black ground, and every container a tone of
    // the accent — the higher the container, the more of the accent it carries.
    val ground = lerp(Color(0xFF111316), accent, 0.03f)
    fun up(f: Float, tint: Float) = lerp(lerp(ground, Color.White, f), accent, tint)
    return darkColorScheme(
        primary = accent,
        onPrimary = Color(0xFF111215),
        primaryContainer = lerp(ground, accent, 0.32f),
        onPrimaryContainer = lerp(accent, Color.White, 0.6f),
        secondary = lerp(accent, Color(0xFFC4C7D0), 0.5f),
        onSecondary = Color(0xFF111215),
        secondaryContainer = lerp(ground, accent, 0.22f),
        onSecondaryContainer = lerp(accent, Color.White, 0.72f),
        tertiary = lerp(accent, Color(0xFF7FD8FF), 0.4f),
        tertiaryContainer = lerp(ground, lerp(accent, Color(0xFF7FD8FF), 0.4f), 0.25f),
        background = ground,
        onBackground = Color(0xFFE6E7EC),
        surface = ground,
        onSurface = Color(0xFFE6E7EC),
        surfaceVariant = up(0.06f, 0.05f),
        onSurfaceVariant = Color(0xFFA6AAB4),
        surfaceContainerLowest = lerp(ground, Color.Black, 0.4f),
        surfaceContainerLow = up(0.025f, 0.03f),
        surfaceContainer = up(0.045f, 0.045f),
        surfaceContainerHigh = up(0.07f, 0.06f),
        surfaceContainerHighest = up(0.10f, 0.07f),
        surfaceBright = up(0.14f, 0.07f),
        surfaceDim = ground,
        outline = Color(0xFF555963),
        outlineVariant = Color(0xFF30333A),
        error = Color(0xFFFF8A80),
        inverseSurface = Color(0xFFE6E7EC),
        inverseOnSurface = ground,
        inversePrimary = lerp(accent, Color.Black, 0.4f),
        scrim = Color.Black,
    )
}

private val type = Typography().let { t ->
    t.copy(
        displaySmall = t.displaySmall.copy(fontWeight = FontWeight.Black, letterSpacing = (-1).sp),
        headlineLarge = t.headlineLarge.copy(fontWeight = FontWeight.Black, letterSpacing = (-0.8).sp),
        headlineMedium = t.headlineMedium.copy(fontWeight = FontWeight.ExtraBold, letterSpacing = (-0.5).sp),
        headlineSmall = t.headlineSmall.copy(fontWeight = FontWeight.Bold, letterSpacing = (-0.3).sp),
        titleLarge = t.titleLarge.copy(fontWeight = FontWeight.Bold, letterSpacing = (-0.2).sp),
        titleMedium = t.titleMedium.copy(fontWeight = FontWeight.SemiBold),
        titleSmall = t.titleSmall.copy(fontWeight = FontWeight.SemiBold),
        labelLarge = t.labelLarge.copy(fontWeight = FontWeight.SemiBold),
        labelSmall = t.labelSmall.copy(fontWeight = FontWeight.SemiBold, letterSpacing = 0.6.sp),
    )
}

/** Section labels: small, spaced, quiet. */
val Kicker = TextStyle(fontSize = 11.sp, fontWeight = FontWeight.Bold, letterSpacing = 1.4.sp)

private val shapes = Shapes(
    extraSmall = androidx.compose.foundation.shape.RoundedCornerShape(8.dp),
    small = androidx.compose.foundation.shape.RoundedCornerShape(12.dp),
    medium = androidx.compose.foundation.shape.RoundedCornerShape(18.dp),
    large = androidx.compose.foundation.shape.RoundedCornerShape(26.dp),
    extraLarge = androidx.compose.foundation.shape.RoundedCornerShape(34.dp),
)

@Composable
fun WetOwlTheme(accent: Accent, cover: CoverColor.Seed? = null, content: @Composable () -> Unit) {
    val context = LocalContext.current
    val wave = if (accent == Accent.COVER && cover != null) rememberWave(cover) else null
    val scheme = when {
        accent == Accent.WALLPAPER && Build.VERSION.SDK_INT >= Build.VERSION_CODES.S -> dynamicDarkColorScheme(context)
        // What is not in a wave of its own turns a little way down the screen.
        wave != null -> wave.scheme(wave.height * 0.35f)
        else -> schemeFor(accentColor(if (accent == Accent.COVER) Accent.EMBER else accent))
    }
    MaterialTheme(colorScheme = scheme, typography = type, shapes = shapes) {
        // Text and icons on the ground are the ground's ink, without a Surface
        // around every screen to say so.
        CompositionLocalProvider(androidx.compose.material3.LocalContentColor provides scheme.onBackground,
            LocalWave provides wave, content = content)
    }
}

/**
 * From one cover's colour to the next as a wave down the screen, not at a cut: each part
 * takes the new colour a moment after the part above it, over [FADE_MS] of its own, the
 * last of them [SPREAD_MS] after the first. Eased in OKLab (lightness and the two colour
 * axes), so the way between two hues goes through what lies between them rather than
 * round the long side of the circle.
 */
@androidx.compose.runtime.Stable
class ColorWave internal constructor(first: CoverColor.Seed) {
    internal var from by androidx.compose.runtime.mutableStateOf(first)
    internal var to by androidx.compose.runtime.mutableStateOf(first)
    internal val clock = androidx.compose.animation.core.Animatable(1f)
    /** The window's height, in px: where "down the screen" is measured against. */
    var height = 1f
        internal set

    /** How far along the colour is at [y] (px from the top of the window), 0 to 1. */
    fun progress(y: Float): Float {
        val c = clock.value
        if (c >= 1f) return 1f
        val delay = (y / height).coerceIn(0f, 1f) * SPREAD_MS
        val t = ((c * TOTAL_MS - delay) / FADE_MS).coerceIn(0f, 1f)
        return androidx.compose.animation.core.FastOutSlowInEasing.transform(t)
    }

    fun seed(y: Float): CoverColor.Seed {
        val p = progress(y)
        return if (p >= 1f) to else mix(from, to, p)
    }

    private var memo: Pair<CoverColor.Seed, ColorScheme>? = null

    /** The scheme at [y]; built once per colour, not once per row. */
    fun scheme(y: Float): ColorScheme {
        val s = seed(y)
        memo?.let { (k, v) -> if (k == s) return v }
        return CoverColor.scheme(s).also { if (s == to) memo = s to it }
    }

    companion object {
        const val FADE_MS = 520f
        const val SPREAD_MS = 420f
        const val TOTAL_MS = FADE_MS + SPREAD_MS

        private fun mix(a: CoverColor.Seed, b: CoverColor.Seed, p: Float): CoverColor.Seed {
            val ra = Math.toRadians(a.h.toDouble()); val rb = Math.toRadians(b.h.toDouble())
            val x = (a.c * kotlin.math.cos(ra) * (1 - p) + b.c * kotlin.math.cos(rb) * p).toFloat()
            val y = (a.c * kotlin.math.sin(ra) * (1 - p) + b.c * kotlin.math.sin(rb) * p).toFloat()
            val h = ((Math.toDegrees(kotlin.math.atan2(y, x).toDouble()) + 360) % 360).toFloat()
            return CoverColor.Seed(a.l + (b.l - a.l) * p, kotlin.math.hypot(x, y), h)
        }
    }
}

val LocalWave = staticCompositionLocalOf<ColorWave?> { null }

@Composable
private fun rememberWave(cover: CoverColor.Seed): ColorWave {
    val wave = androidx.compose.runtime.remember { ColorWave(cover) }
    wave.height = androidx.compose.ui.platform.LocalWindowInfo.current.containerSize.height.toFloat().coerceAtLeast(1f)
    androidx.compose.runtime.LaunchedEffect(cover) {
        if (cover == wave.to) return@LaunchedEffect
        // Mid-wave, it sets off again from where the middle of the screen has got to.
        wave.from = wave.seed(wave.height / 2)
        wave.to = cover
        wave.clock.snapTo(0f)
        wave.clock.animateTo(1f, androidx.compose.animation.core.tween(ColorWave.TOTAL_MS.toInt(),
            easing = androidx.compose.animation.core.LinearEasing))
    }
    return wave
}

/**
 * A part of the screen that turns to a new cover colour in its own moment of the wave,
 * by where it is. [content] puts the modifier it is handed on its outermost element.
 * Where to measures position on every scroll is kept out of state: it is only read while a
 * wave runs, so scrolling never recomposes for it.
 */
@Composable
fun Wave(content: @Composable (Modifier) -> Unit) {
    val wave = LocalWave.current ?: return content(Modifier)
    val at = androidx.compose.runtime.remember { floatArrayOf(Float.NaN) }
    val y = at[0].takeUnless { it.isNaN() } ?: (wave.height * 0.35f)
    MaterialTheme(colorScheme = wave.scheme(y)) {
        content(Modifier.onGloballyPositioned { at[0] = it.boundsInWindow().center.y })
    }
}
