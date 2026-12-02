package dance.duckduck.wetowl

import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.colorspace.ColorSpaces
import dance.duckduck.wetowl.ui.theme.ColorWave
import dance.duckduck.wetowl.ui.theme.CoverColor
import kotlinx.coroutines.runBlocking
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test

/** A new cover's colours come down the screen: the top first, the bottom a moment after. */
class ColorWaveTest {
    private val red = CoverColor.Seed(0.7f, 0.18f, 25f)
    private val blue = CoverColor.Seed(0.7f, 0.15f, 260f)

    private fun wave(at: Float) = ColorWave(red).apply {
        height = 2000f
        runBlocking { retarget(blue); clock.snapTo(at) }
    }

    @Test fun the_top_turns_before_the_bottom() {
        val w = wave(0.4f)
        val top = w.progress(0f); val middle = w.progress(1000f); val bottom = w.progress(2000f)
        assertTrue("top $top, middle $middle, bottom $bottom", top > middle && middle > bottom)
    }

    @Test fun it_starts_everywhere_old_and_ends_everywhere_new() {
        listOf(0f, 1000f, 2000f).forEach { y ->
            assertEquals(0f, wave(0f).progress(y), 0f)
            assertEquals(CoverColor.scheme(red).primary, wave(0f).scheme(y).primary)
            assertEquals(1f, wave(1f).progress(y), 0f)
            val want = CoverColor.scheme(blue); val got = wave(1f).scheme(y)
            assertEquals(want.primary, got.primary)
            assertEquals(want.background, got.background)
            assertEquals(want.surfaceContainer, got.surfaceContainer)
        }
    }

    @Test fun slow_and_gentle() {
        // The delay down the whole screen is well under one part's own fade, so neighbours
        // never stand far apart; and the whole of it slow enough to read as a fade.
        assertTrue(ColorWave.SPREAD_MS < ColorWave.FADE_MS * 0.5f)
        assertTrue(ColorWave.TOTAL_MS >= 1400f)
    }

    private fun lab(c: Color) = c.convert(ColorSpaces.Oklab)

    @Test fun no_flash_on_the_way() {
        // Red to blue went through the grey scheme's pale accent half way. Now each colour
        // goes straight from its old to its new: never lighter or darker than both ends,
        // and no step of 1% moves it far.
        val a = CoverColor.scheme(red); val b = CoverColor.scheme(blue)
        for (pick in listOf<(androidx.compose.material3.ColorScheme) -> Color>({ it.primary }, { it.background },
            { it.surfaceContainer }, { it.onPrimaryContainer })) {
            val la = lab(pick(a)).red; val lb = lab(pick(b)).red
            var last = lab(pick(a))
            for (i in 1..100) {
                val c = lab(pick(ColorWave.mix(a, b, i / 100f)))
                assertTrue("lightness ${c.red} at $i%", c.red in (minOf(la, lb) - 0.01f)..(maxOf(la, lb) + 0.01f))
                val step = kotlin.math.abs(c.red - last.red) + kotlin.math.abs(c.green - last.green) + kotlin.math.abs(c.blue - last.blue)
                assertTrue("step $step at $i%", step < 0.03f)
                last = c
            }
        }
    }
}
