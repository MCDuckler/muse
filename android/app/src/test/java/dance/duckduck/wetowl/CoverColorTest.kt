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
import androidx.compose.foundation.layout.fillMaxHeight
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
import androidx.compose.runtime.getValue
import androidx.compose.runtime.setValue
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

    /**
     * A deep blue cover (big blue letters and a red face on black, as on RETOX DETOX) came
     * out nearly white: a blue that light cannot hold its colour, and it was only ever made
     * lighter. It stays a blue a person would call blue.
     */
    @Test fun aDeepBlueStaysBlue() {
        val b = cover { s ->
            drawRect(0f, 0f, s.toFloat(), s.toFloat(), p(0xFF000000))
            drawRect(20f, 20f, s - 20f, 90f, p(0xFF0A10F0))
            drawRect(20f, s - 90f, s - 20f, s - 20f, p(0xFF0A10F0))
            drawCircle(s / 2f, s / 2f, 60f, p(0xFF902020))
        }
        val seed = CoverColor.seed(b)
        assertTrue("seed $seed is blue", !seed.grey && seed.h in 240f..290f)
        val accent = CoverColor.accent(seed)
        val lab = accent.convert(androidx.compose.ui.graphics.colorspace.ColorSpaces.Oklab)
        val chroma = kotlin.math.hypot(lab.green, lab.blue)
        assertTrue("accent $accent has colour: chroma $chroma", chroma >= 0.1f)
        assertTrue("accent $accent is not near white: L ${lab.red}", lab.red <= 0.8f)
        assertTrue("accent $accent is blue, not purple or grey", accent.blue > accent.red && accent.blue > accent.green)
    }

    /**
     * Real sleeves, from a music folder on this computer (WETOWL_COVERS): each beside the
     * colour taken from it and the app lit with it, to be looked at. Not run without one;
     * the covers are read where they are, never copied into the project.
     */
    @Test fun realCovers() {
        val root = System.getenv("WETOWL_COVERS")?.let { java.io.File(it) }?.takeIf { it.isDirectory }
        org.junit.Assume.assumeTrue("no WETOWL_COVERS folder", root != null)
        val files = root!!.walkTopDown().maxDepth(4)
            .filter { it.isFile && it.name.equals("Folder.jpg", ignoreCase = true) }
            .sortedBy { it.path.lowercase() }.toList()
        // Spread through the folder rather than the first few artists alone.
        val picked = (0 until 36).mapNotNull { files.getOrNull(it * files.size / 36) }.distinct()
        val covers = picked.mapNotNull { f ->
            val opts = android.graphics.BitmapFactory.Options().apply { inSampleSize = 4 }
            android.graphics.BitmapFactory.decodeFile(f.path, opts)?.let { f.parentFile!!.name to it }
        }
        org.junit.Assert.assertTrue("covers read: ${covers.size} of ${picked.size} (${files.size} found)", covers.size >= picked.size / 2)
        val pages = covers.chunked(12)
        val allSeeds = pages.map { ch -> ch.map { CoverColor.seed(it.second) } }
        var page by androidx.compose.runtime.mutableIntStateOf(0)
        compose.setContent {
                val chunk = pages[page]
                val seeds = allSeeds[page]
                MaterialTheme {
                    Column(Modifier.background(Color(0xFF111316)).padding(10.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) {
                        for ((i, c) in chunk.withIndex()) {
                            val scheme = CoverColor.scheme(seeds[i])
                            Row(verticalAlignment = Alignment.CenterVertically) {
                                Image(c.second.asImageBitmap(), null, Modifier.size(58.dp).clip(RoundedCornerShape(8.dp)),
                                    contentScale = androidx.compose.ui.layout.ContentScale.Crop)
                                Spacer(Modifier.width(8.dp))
                                Box(Modifier.size(width = 70.dp, height = 58.dp).clip(RoundedCornerShape(8.dp)).background(scheme.primary))
                                Spacer(Modifier.width(8.dp))
                                // The app's tab bar in it: the well on the bar, the lit icon.
                                Row(Modifier.weight(1f).height(46.dp).clip(RoundedCornerShape(14.dp))
                                    .background(scheme.surfaceContainerHigh).padding(4.dp)) {
                                    Box(Modifier.weight(1f).fillMaxHeight().clip(RoundedCornerShape(10.dp)).background(scheme.secondaryContainer),
                                        contentAlignment = Alignment.Center) { Text("Home", color = scheme.primary, style = MaterialTheme.typography.labelMedium) }
                                    Box(Modifier.weight(1f).fillMaxHeight(), contentAlignment = Alignment.Center) {
                                        Text(c.first.take(14), color = scheme.onSurfaceVariant, style = MaterialTheme.typography.labelSmall, maxLines = 1)
                                    }
                                }
                            }
                        }
                    }
                }
        }
        for (n in pages.indices) {
            page = n
            compose.waitForIdle()
            compose.onRoot().captureRoboImage("build/screens/46-real-covers-${n + 1}.png")
        }
    }
}
