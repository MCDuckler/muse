package dance.duckduck.wetowl

import android.graphics.Bitmap
import android.graphics.Canvas
import android.graphics.LinearGradient
import android.graphics.Paint
import android.graphics.RadialGradient
import android.graphics.Shader
import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.FilledTonalButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Slider
import androidx.compose.material3.Text
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.test.junit4.createComposeRule
import androidx.compose.ui.test.onRoot
import androidx.compose.ui.unit.dp
import com.github.takahirom.roborazzi.captureRoboImage
import dance.duckduck.wetowl.ui.theme.CoverColor
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config
import org.robolectric.annotation.GraphicsMode
import kotlin.random.Random

/**
 * The cover theme's colour picker, run on covers drawn to be hard in the usual ways: a
 * small bright thing on a big dark ground, a mostly white sleeve, a black-and-white photo,
 * two colours fighting. Drawn into build/screens/ to be looked at.
 */
@RunWith(RobolectricTestRunner::class)
@GraphicsMode(GraphicsMode.Mode.NATIVE)
@Config(sdk = [35], qualifiers = "w411dp-h891dp-night-xxhdpi", application = android.app.Application::class)
class CoverColorTest {
    @get:Rule val compose = createComposeRule()

    private fun cover(paint: Canvas.(Int) -> Unit): Bitmap {
        val b = Bitmap.createBitmap(300, 300, Bitmap.Config.ARGB_8888)
        Canvas(b).paint(300); return b
    }

    private fun p(c: Long) = Paint().apply { color = c.toInt(); isAntiAlias = true }

    /** Each cover, and what a person would call its colour. */
    private val covers: List<Triple<String, Bitmap, String>> = listOf(
        Triple("Sun on a night sky", cover { s ->
            drawRect(0f, 0f, s.toFloat(), s.toFloat(), Paint().apply {
                shader = LinearGradient(0f, 0f, 0f, s.toFloat(), 0xFF0B1026.toInt(), 0xFF1B1F3A.toInt(), Shader.TileMode.CLAMP) })
            drawCircle(s * 0.62f, s * 0.42f, s * 0.13f, p(0xFFFF8A1E))
            drawRect(0f, s * 0.78f, s.toFloat(), s.toFloat(), p(0xFF05070F))
        }, "orange"),
        Triple("Forest", cover { s ->
            val r = Random(1)
            drawRect(0f, 0f, s.toFloat(), s.toFloat(), p(0xFF1E2B1A))
            repeat(400) { drawCircle(r.nextFloat() * s, r.nextFloat() * s, 6f + r.nextFloat() * 14f,
                p(listOf(0xFF2F6B2A, 0xFF4E8F3A, 0xFF3A5A2C, 0xFF6B4A2B)[r.nextInt(4)])) }
        }, "green"),
        Triple("White sleeve, red logo", cover { s ->
            drawRect(0f, 0f, s.toFloat(), s.toFloat(), p(0xFFF4F1EA))
            drawCircle(s / 2f, s / 2f, s * 0.12f, p(0xFFD7261E))
            drawRect(s * 0.2f, s * 0.8f, s * 0.8f, s * 0.83f, p(0xFF222222))
        }, "red"),
        Triple("Black and white photo", cover { s ->
            val r = Random(2)
            drawRect(0f, 0f, s.toFloat(), s.toFloat(), Paint().apply {
                shader = RadialGradient(s * 0.4f, s * 0.4f, s * 0.8f, 0xFFDDDDDD.toInt(), 0xFF111111.toInt(), Shader.TileMode.CLAMP) })
            repeat(300) { val g = r.nextInt(256); drawCircle(r.nextFloat() * s, r.nextFloat() * s, 3f,
                Paint().apply { color = android.graphics.Color.rgb(g, g, g) }) }
        }, "grey"),
        Triple("Pink and teal", cover { s ->
            drawRect(0f, 0f, s * 0.6f, s.toFloat(), p(0xFFF06BA8))
            drawRect(s * 0.6f, 0f, s.toFloat(), s.toFloat(), p(0xFF1FA6A0))
        }, "pink"),
        Triple("Portrait, blue eyes", cover { s ->
            drawRect(0f, 0f, s.toFloat(), s.toFloat(), p(0xFF2A2420))
            drawOval(s * 0.2f, s * 0.1f, s * 0.8f, s * 0.95f, p(0xFFD9A98A))
            drawCircle(s * 0.38f, s * 0.42f, s * 0.04f, p(0xFF2F7FE0))
            drawCircle(s * 0.62f, s * 0.42f, s * 0.04f, p(0xFF2F7FE0))
        }, "skin"),
        Triple("Purple haze", cover { s ->
            drawRect(0f, 0f, s.toFloat(), s.toFloat(), Paint().apply {
                shader = LinearGradient(0f, 0f, s.toFloat(), s.toFloat(), 0xFF3A0F5C.toInt(), 0xFF9B3FD1.toInt(), Shader.TileMode.CLAMP) })
            drawRect(0f, s * 0.7f, s.toFloat(), s.toFloat(), p(0xFF120818))
        }, "purple"),
        Triple("Yellow type on black", cover { s ->
            drawRect(0f, 0f, s.toFloat(), s.toFloat(), p(0xFF0A0A0A))
            for (i in 0 until 5) drawRect(s * 0.1f, s * (0.15f + i * 0.15f), s * (0.5f + i * 0.08f), s * (0.22f + i * 0.15f), p(0xFFFFD21F))
        }, "yellow"),
    )

    @Test fun picksTheColourAPersonWouldName() {
        val seeds = covers.map { (_, b, _) -> CoverColor.seed(b) }
        fun hueOf(i: Int) = seeds[i].h
        fun near(h: Float, want: Float, by: Float = 30f) = kotlin.math.abs(((h - want + 540f) % 360f) - 180f) <= by
        val log = covers.indices.joinToString { "${covers[it].first}: ${seeds[it]}" }
        assertTrue("the sun, not the night: $log", near(hueOf(0), 60f, 35f))       // orange
        assertTrue("green for the forest: $log", near(hueOf(1), 140f, 35f))
        assertTrue("the logo, not the paper: $log", near(hueOf(2), 28f, 25f) && !seeds[2].grey)
        assertTrue("grey for a grey photo: $log", seeds[3].grey)
        assertTrue("purple for the haze: $log", near(hueOf(6), 315f, 30f))
        assertTrue("yellow on black: $log", near(hueOf(7), 100f, 25f))

        compose.setContent {
            MaterialTheme {
                Column(Modifier.background(Color(0xFF111316)).padding(12.dp), verticalArrangement = Arrangement.spacedBy(10.dp)) {
                    for ((i, c) in covers.withIndex()) {
                        val scheme = CoverColor.scheme(seeds[i])
                        Row(verticalAlignment = Alignment.CenterVertically) {
                            Image(c.second.asImageBitmap(), null, Modifier.size(76.dp).clip(RoundedCornerShape(10.dp)))
                            Spacer(Modifier.width(10.dp))
                            Column(Modifier.weight(1f)) {
                                Text(c.first, color = Color.White, style = MaterialTheme.typography.labelLarge)
                                Spacer(Modifier.height(4.dp))
                                Row(horizontalArrangement = Arrangement.spacedBy(4.dp)) {
                                    for (col in listOf(scheme.primary, scheme.primaryContainer, scheme.secondary,
                                        scheme.secondaryContainer, scheme.tertiary, scheme.surfaceContainerHigh)) {
                                        Box(Modifier.size(26.dp).clip(CircleShape).background(col))
                                    }
                                }
                            }
                            MaterialTheme(colorScheme = scheme) {
                                Column(Modifier.width(150.dp).clip(RoundedCornerShape(16.dp))
                                    .background(scheme.background).padding(8.dp)) {
                                    FilledTonalButton(onClick = {}, Modifier.height(32.dp)) { Text("Play", style = MaterialTheme.typography.labelMedium) }
                                    Slider(0.4f, {}, Modifier.height(24.dp))
                                    Text("Now playing", color = scheme.primary, style = MaterialTheme.typography.labelMedium)
                                }
                            }
                        }
                    }
                }
            }
        }
        compose.waitForIdle()
        compose.onRoot().captureRoboImage("build/screens/40-cover-colours.png")
    }
}
