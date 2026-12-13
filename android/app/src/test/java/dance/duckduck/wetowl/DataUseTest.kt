package dance.duckduck.wetowl

import android.content.Context
import android.os.Looper
import androidx.test.core.app.ApplicationProvider
import dance.duckduck.wetowl.core.Api
import dance.duckduck.wetowl.core.DataPrefs
import dance.duckduck.wetowl.core.Prefs
import dance.duckduck.wetowl.core.Track
import dance.duckduck.wetowl.core.saverNow
import dance.duckduck.wetowl.player.Offline
import dance.duckduck.wetowl.player.Playback
import dance.duckduck.wetowl.player.cacheKey
import dance.duckduck.wetowl.player.isKeptKey
import dance.duckduck.wetowl.player.requirementsFor
import dance.duckduck.wetowl.player.streamKey
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.cancel
import kotlinx.serialization.json.jsonObject
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.Shadows.shadowOf
import org.robolectric.annotation.Config

/** Spending less data: the lighter copy, streamed songs kept, downloads on Wi-Fi. */
@RunWith(RobolectricTestRunner::class)
@Config(sdk = [35], application = android.app.Application::class)
class DataUseTest {
    private val api = Api(base = "https://house.test")
    private fun song(id: Int = 7, version: String? = "a1b2c3d4e5f6", bytes: Long? = 9_000_000, url: String = "/tracks/$id/stream") =
        Track(id, "Song $id", state = "ready", streamUrl = url, audioVersion = version, bytes = bytes)

    @Test fun `the lighter copy is asked for with q=saver, after any query already there`() {
        assertEquals("https://house.test/tracks/7/stream", api.streamUrl(song()))
        assertEquals("https://house.test/tracks/7/stream?q=saver", api.streamUrl(song(), saver = true))
        assertEquals("https://house.test/tracks/7/stream?k=abc&q=saver",
            api.streamUrl(song(url = "/tracks/7/stream?k=abc"), saver = true))
    }

    @Test fun `a streamed song is kept by song, file and copy`() {
        assertEquals("track-7-a1b2c3d4e5f6-full", streamKey(song(), saver = false))
        assertEquals("track-7-a1b2c3d4e5f6-saver", streamKey(song(), saver = true))
        assertEquals("a new file is a new key", "track-7-ffffffffffff-full", streamKey(song(version = "ffffffffffff"), false))
        assertEquals("an older house: the size tells files apart", "track-7-b9000000-full", streamKey(song(version = null), false))
        assertNull("nothing to tell files apart: not kept", streamKey(song(version = null, bytes = null), false))
    }

    @Test fun `kept keys and streamed keys are told apart`() {
        assertTrue(isKeptKey(cacheKey(7)))
        assertFalse(isKeptKey(streamKey(song(), false)))
        assertFalse(isKeptKey(null))
        assertFalse(isKeptKey("https://house.test/tracks/7/stream"))
    }

    @Test fun `the lighter copy never, on a data plan, or always`() {
        assertFalse(saverNow("normal", metered = false)); assertFalse(saverNow("normal", metered = true))
        assertFalse(saverNow("mobile", metered = false)); assertTrue(saverNow("mobile", metered = true))
        assertTrue(saverNow("always", metered = false)); assertTrue(saverNow("always", metered = true))
    }

    @Test fun `a song reads with or without its file's version`() {
        val withIt = Track.from(Api.JSON.parseToJsonElement(
            """{"id":3,"title":"x","state":"ready","stream_url":"/tracks/3/stream","audio_version":"0123456789ab","bytes":4096}""").jsonObject)
        assertEquals("0123456789ab", withIt.audioVersion)
        assertEquals(4096L, withIt.bytes)
        val without = Track.from(Api.JSON.parseToJsonElement("""{"id":3,"title":"x"}""").jsonObject)
        assertNull(without.audioVersion)
        assertNull(without.bytes)
    }

    @Test fun `a kept song keeps its key and the whole copy, a streamed one gets the lighter copy`() {
        val context = ApplicationProvider.getApplicationContext<Context>()
        val p = Playback(context, api, isKept = { it == 1 }, saverNow = { true }) {}
        try {
            val kept = p.itemFor(song(id = 1))
            assertEquals(cacheKey(1), kept.localConfiguration?.customCacheKey)
            assertEquals("https://house.test/tracks/1/stream", kept.localConfiguration?.uri.toString())

            val streamed = p.itemFor(song(id = 2))
            assertEquals("track-2-a1b2c3d4e5f6-saver", streamed.localConfiguration?.customCacheKey)
            assertEquals("https://house.test/tracks/2/stream?q=saver", streamed.localConfiguration?.uri.toString())
        } finally {
            p.release()
        }
    }

    @Test fun `downloads wait for Wi-Fi as the setting says, and follow it as it changes`() {
        assertTrue(requirementsFor(true).isUnmeteredNetworkRequired)
        assertFalse(requirementsFor(false).isUnmeteredNetworkRequired)
        assertTrue(requirementsFor(false).isNetworkRequired)

        val context = ApplicationProvider.getApplicationContext<Context>()
        val prefs = Prefs(context)
        val scope = CoroutineScope(SupervisorJob() + Dispatchers.Main.immediate)
        val offline = Offline(context, api, scope, prefs)
        try {
            shadowOf(Looper.getMainLooper()).idle()
            assertTrue("Wi-Fi only by default", offline.manager.requirements.isUnmeteredNetworkRequired)
            prefs.setLiveFlag(DataPrefs.WIFI_ONLY, false)
            shadowOf(Looper.getMainLooper()).idle()
            assertFalse(offline.manager.requirements.isUnmeteredNetworkRequired)
            prefs.setLiveFlag(DataPrefs.WIFI_ONLY, true)
            shadowOf(Looper.getMainLooper()).idle()
            assertTrue(offline.manager.requirements.isUnmeteredNetworkRequired)
        } finally {
            scope.cancel()
            offline.manager.release()
            offline.cache.release()
            offline.streamed.release()
        }
    }
}
