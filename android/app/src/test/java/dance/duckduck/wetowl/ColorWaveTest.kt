package dance.duckduck.wetowl

import dance.duckduck.wetowl.ui.theme.ColorWave
import dance.duckduck.wetowl.ui.theme.CoverColor
import kotlinx.coroutines.runBlocking
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test

/** A new cover's colour comes down the screen: the top first, the bottom a moment after. */
class ColorWaveTest {
    private val red = CoverColor.Seed(0.7f, 0.18f, 25f)
    private val blue = CoverColor.Seed(0.7f, 0.15f, 260f)

    private fun wave(at: Float) = ColorWave(red).apply {
        height = 2000f
        runBlocking { from = red; to = blue; clock.snapTo(at) }
    }

    @Test fun the_top_turns_before_the_bottom() {
        val w = wave(0.4f)
        val top = w.progress(0f); val middle = w.progress(1000f); val bottom = w.progress(2000f)
        assertTrue("top $top, middle $middle, bottom $bottom", top > middle && middle > bottom)
    }

    @Test fun it_starts_everywhere_old_and_ends_everywhere_new() {
        listOf(0f, 1000f, 2000f).forEach { y ->
            assertEquals(0f, wave(0f).progress(y), 0f)
            assertEquals(1f, wave(1f).progress(y), 0f)
            assertEquals(blue, wave(1f).seed(y))
        }
    }

    @Test fun the_bottom_has_not_started_when_the_top_is_well_on() {
        // A wave, not everything at once: the delay down the screen is most of a fade.
        val w = wave(ColorWave.SPREAD_MS * 0.9f / ColorWave.TOTAL_MS)
        assertTrue(w.progress(0f) > 0.5f)
        assertEquals(0f, w.progress(2000f), 0f)
    }

    @Test fun between_two_hues_it_goes_the_short_way() {
        // Red (25°) to blue (260°): the short way is through purple, not through green.
        val h = wave(0.5f).seed(0f).h
        assertTrue("hue $h", h > 260f || h < 25f)
    }
}
