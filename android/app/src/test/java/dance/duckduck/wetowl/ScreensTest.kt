package dance.duckduck.wetowl

import android.content.Context
import android.graphics.Bitmap
import android.graphics.Canvas
import android.graphics.LinearGradient
import android.graphics.Paint
import android.graphics.Shader
import android.os.Looper
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.material3.MaterialTheme
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.ui.Modifier
import androidx.compose.ui.test.junit4.createComposeRule
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.onNodeWithContentDescription
import androidx.compose.ui.test.onRoot
import androidx.compose.ui.test.swipe
import androidx.compose.ui.test.click
import androidx.compose.runtime.setValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.getValue
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.ui.test.performScrollToIndex
import androidx.compose.ui.test.swipeRight
import androidx.compose.ui.test.swipeLeft
import androidx.compose.ui.test.performTouchInput
import androidx.compose.ui.test.onAllNodesWithContentDescription
import androidx.compose.ui.test.onAllNodesWithText
import androidx.compose.ui.test.onLast
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performTextInput
import androidx.compose.ui.test.hasSetTextAction
import androidx.test.core.app.ApplicationProvider
import coil3.ImageLoader
import coil3.SingletonImageLoader
import coil3.asImage
import coil3.decode.DataSource
import coil3.intercept.Interceptor
import coil3.request.ImageResult
import coil3.request.SuccessResult
import com.github.takahirom.roborazzi.captureRoboImage
import dance.duckduck.wetowl.core.Accent
import dance.duckduck.wetowl.ui.*
import dance.duckduck.wetowl.ui.ArtistScreen
import dance.duckduck.wetowl.ui.Go
import dance.duckduck.wetowl.ui.LocalGo
import dance.duckduck.wetowl.ui.LocalStore
import dance.duckduck.wetowl.ui.LoginScreen
import dance.duckduck.wetowl.ui.NowPlayingScreen
import dance.duckduck.wetowl.ui.PlaylistScreen
import dance.duckduck.wetowl.ui.QueueScreen
import dance.duckduck.wetowl.ui.SettingsScreen
import dance.duckduck.wetowl.ui.theme.WetOwlTheme
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.ui.unit.dp
import org.junit.After
import org.junit.Before
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.Shadows.shadowOf
import org.robolectric.annotation.Config
import org.robolectric.annotation.GraphicsMode
import kotlin.math.abs

/**
 * Every screen drawn against a fake house, at a phone's size, into
 * build/screens/ — the way to look at this app without a phone.
 */
@RunWith(RobolectricTestRunner::class)
@GraphicsMode(GraphicsMode.Mode.NATIVE)
@Config(sdk = [35], qualifiers = "w411dp-h891dp-night-xxhdpi", application = android.app.Application::class)
class ScreensTest {
    @get:Rule val compose = createComposeRule()

    private lateinit var house: FakeHouse
    private lateinit var store: Store

    private val go = object : Go {
        override fun artist(name: String, act: String?) {}
        override fun album(name: String?, artist: String?, remoteId: String?) {}
        override fun playlist(id: Int) {}
        override fun queue() {}
        override fun settings() {}
        override fun back() {}
        override fun web(url: String) {}
        override fun open(route: String) {}
    }

    @Before
    fun setUp() {
        house = FakeHouse()
        val context = ApplicationProvider.getApplicationContext<Context>()
        context.getSharedPreferences("wetowl", Context.MODE_PRIVATE).edit()
            .putString("server", house.base).putString("token", "t").putString("user", "joe")
            .putString("accent", accent.id).commit()
        // Covers drawn rather than fetched: a gradient per address, so each looks its own.
        SingletonImageLoader.setUnsafe(ImageLoader.Builder(context).components { add(FakeCovers) }.build())
        store = Store(context)
    }

    @After
    fun tearDown() {
        store.playback.release()
        store.offline.manager.release()
        store.offline.cache.release()
        store.offline.streamed.release()
        house.server.close()
    }

    private val accent = Accent.EMBER

    private object FakeCovers : Interceptor {
        override suspend fun intercept(chain: Interceptor.Chain): ImageResult {
            val key = chain.request.data.toString()
            val h = abs(key.hashCode())
            val bmp = Bitmap.createBitmap(256, 256, Bitmap.Config.ARGB_8888)
            val c = Canvas(bmp)
            val hue = (h % 360).toFloat()
            val a = android.graphics.Color.HSVToColor(floatArrayOf(hue, 0.65f, 0.85f))
            val b = android.graphics.Color.HSVToColor(floatArrayOf((hue + 60) % 360, 0.8f, 0.3f))
            c.drawRect(0f, 0f, 256f, 256f, Paint().apply {
                shader = LinearGradient(0f, 0f, 256f, 256f, a, b, Shader.TileMode.CLAMP)
            })
            c.drawCircle(128f + (h % 60) - 30, 128f, 70f, Paint().apply {
                color = android.graphics.Color.argb(70, 255, 255, 255); isAntiAlias = true
            })
            return SuccessResult(bmp.asImage(), chain.request, DataSource.MEMORY)
        }
    }

    /** Let the fake house answer and the main thread catch up. */
    private fun settle(until: () -> Boolean = { false }, ms: Long = 1500) {
        val end = System.currentTimeMillis() + ms
        while (System.currentTimeMillis() < end) {
            // The main looper's clock moves only when told: delays (a debounce) need it.
            shadowOf(Looper.getMainLooper()).idleFor(java.time.Duration.ofMillis(25))
            compose.mainClock.advanceTimeBy(25)
            compose.waitForIdle()
            if (until()) break
            Thread.sleep(25)
        }
        shadowOf(Looper.getMainLooper()).idle()
        compose.waitForIdle()
    }

    private fun show(cover: Boolean = false, content: @Composable () -> Unit) {
        compose.setContent {
            WetOwlTheme(if (cover) Accent.COVER else accent, if (cover) rememberCoverSeed(store) else null) {
                CompositionLocalProvider(LocalStore provides store, LocalGo provides go) {
                    Box(Modifier.fillMaxSize().background(MaterialTheme.colorScheme.background)) { content() }
                }
            }
        }
    }

    private fun shot(name: String) = compose.onRoot().captureRoboImage("build/screens/$name.png")

    private fun startSignedIn() {
        store.start()
        settle(until = { store.playback.now.value.track != null && store.home.value.isNotEmpty() }, ms = 6000)
    }

    @Test fun login() {
        store.signOut()
        show { LoginScreen() }
        settle()
        shot("01-login")
    }

    @Test fun home() {
        startSignedIn()
        show { Shell() }
        settle(ms = 800)
        shot("02-home")
    }

    @Test fun playerInShell() {
        startSignedIn()
        show { Shell() }
        settle(ms = 800)
        val name = store.playback.now.value.track!!.name
        compose.onAllNodesWithText(name).onLast().performClick()
        settle(ms = 1200)
        shot("21-player-with-tabs")
    }

    @Test fun queueTab() {
        startSignedIn()
        show { Shell() }
        settle(ms = 800)
        compose.onNodeWithContentDescription("Queue").performClick()
        settle(ms = 1200)
        shot("22-queue-tab")
    }

    @Test fun search() {
        startSignedIn()
        show { Shell() }
        settle(ms = 300)
        compose.onNodeWithContentDescription("Search").performClick()
        settle(ms = 300)
        compose.onNode(hasSetTextAction()).performTextInput("fjaak")
        settle(until = { house.asked.any { it.startsWith("GET /search") } }, ms = 3000)
        settle(ms = 600)
        shot("03-search")
    }

    @Test fun library() {
        startSignedIn()
        show { Shell() }
        settle(ms = 300)
        compose.onNodeWithContentDescription("Library").performClick()
        settle(ms = 1200)
        shot("04-library")
    }

    @Test fun libraryFolderOpen() {
        startSignedIn()
        show { Shell() }
        settle(ms = 300)
        compose.onNodeWithContentDescription("Library").performClick()
        settle(ms = 1200)
        compose.onNodeWithText("Driving").performClick()
        settle(ms = 600)
        shot("23-library-folder-open")
        compose.onNodeWithContentDescription("Folder options").performClick()
        settle(ms = 600)
        shot("24-folder-menu")
    }

    @Test fun shelvesInEachOrder() {
        val fav = dance.duckduck.wetowl.core.Playlist(1, "Favourites", kind = "favourites", placePos = 9)
        val a = dance.duckduck.wetowl.core.Playlist(2, "Alpha", placePos = 2, pinned = true, lastOpenedAt = "2026-11-01")
        val b = dance.duckduck.wetowl.core.Playlist(3, "beta", placePos = 0, lastOpenedAt = "2026-11-20")
        val c = dance.duckduck.wetowl.core.Playlist(4, "Gamma", placePos = null, kind = "spotify")
        val all = listOf(c, b, a, fav)
        fun ids(s: LibrarySort) = shelfOrder(all, s).map { it.id }
        // Favourites always first; your own order ignores pins; the rest put pins next.
        org.junit.Assert.assertEquals(listOf(1, 3, 2, 4), ids(LibrarySort.HAND))
        org.junit.Assert.assertEquals(listOf(1, 2, 3, 4), ids(LibrarySort.NAME))
        org.junit.Assert.assertEquals(listOf(1, 2, 3, 4), ids(LibrarySort.RECENT))
        org.junit.Assert.assertEquals(listOf(1, 2, 3, 4), ids(LibrarySort.SOURCE))
    }

    @Test fun picking() {
        startSignedIn()
        show { Shell() }
        settle(ms = 300)
        compose.onNodeWithContentDescription("Queue").performClick()
        settle(ms = 1000)
        store.selection.value = store.playback.now.value.queue!!.items.take(3)
        settle(ms = 600)
        shot("27-picking")
    }

    @Test fun draggingOneOfSeveralPickedCarriesThemAll() {
        startSignedIn()
        val rows = store.playback.now.value.queue!!.items.take(8)
        var moved: Pair<List<Int>, Int>? = null
        show {
            dance.duckduck.wetowl.ui.QueueList(rows, litRow = 0, overlay = 0.dp, onTap = {},
                onMove = { _, _ -> }, onRemove = null, onMoveMany = { froms, to -> moved = froms to to })
        }
        settle(ms = 400)
        fun carry(handle: Int, by: Float) {
            compose.onAllNodesWithContentDescription("Hold to move", useUnmergedTree = true)[handle].performTouchInput {
                swipe(center, center + androidx.compose.ui.geometry.Offset(0f, by), durationMillis = 900)
            }
            settle(ms = 500)
        }
        // One row on its own first: the plain move still works.
        carry(5, 200f)
        store.selection.value = listOf(rows[1], rows[3])
        settle(ms = 400)
        // The handle of the second row, held and carried down past a few rows.
        carry(1, 700f)
        org.junit.Assert.assertEquals("both picked rows went together", listOf(1, 3), moved?.first)
        org.junit.Assert.assertTrue("they went further down: $moved", (moved?.second ?: 0) > 1)
        org.junit.Assert.assertEquals("and are still picked", 2, store.selection.value.size)
    }

    @Test fun singleDragsLandWhereDroppedAndStay() {
        startSignedIn()
        house.moveDelayMs = 400
        show { Shell() }
        settle(ms = 300)
        compose.onNodeWithContentDescription("Queue").performClick()
        settle(ms = 1000)
        fun order() = store.playback.now.value.queue!!.items.map { it.rowKey }
        fun carry(handle: Int, by: Float) {
            compose.onAllNodesWithContentDescription("Hold to move", useUnmergedTree = true)[handle].performTouchInput {
                swipe(center, center + androidx.compose.ui.geometry.Offset(0f, by), durationMillis = 700)
            }
            settle(ms = 150)
        }
        // Several in a row, each before the house has answered the last.
        val moves = listOf(0 to 260f, 4 to -200f, 2 to 240f, 6 to -330f)
        for ((h, by) in moves) {
            val before = order()
            val key = before[h]
            carry(h, by)
            val after = order()
            org.junit.Assert.assertEquals("the others keep their order ($h by $by)", before - key, after - key)
            org.junit.Assert.assertNotEquals("the one carried moved ($h by $by)", before.indexOf(key), after.indexOf(key))
        }
        val drawn = order()
        settle(until = { house.asked.count { it.endsWith("/move") } >= moves.size }, ms = 6000)
        settle(ms = 1500)
        val houseKeys = synchronized(house.tonight) { house.tonight.map { "i${it.second}" } }
        org.junit.Assert.assertEquals("the house has what was drawn", drawn, houseKeys)
        org.junit.Assert.assertEquals("and the app still shows it", drawn, order())
        val shown = compose.onAllNodesWithContentDescription("Hold to move", useUnmergedTree = true).fetchSemanticsNodes().size
        org.junit.Assert.assertTrue(shown > 0)
    }

    @Test fun quickDragsOnASlowLongPlaylistMoveTheSongCarried() {
        startSignedIn()
        house.playlistReadDelayMs = 2500
        show { dance.duckduck.wetowl.ui.PlaylistScreen(9, PaddingValues()) }
        settle(until = { compose.onAllNodesWithContentDescription("Hold to move", useUnmergedTree = true).fetchSemanticsNodes().size > 3 }, ms = 4000)
        val titles = (0 until 10).map { house.title(it) }.toSet()
        // The rows' titles from top to bottom, as drawn.
        fun drawn() = compose.onAllNodes(androidx.compose.ui.test.hasText("", substring = true), useUnmergedTree = true)
            .fetchSemanticsNodes()
            .mapNotNull { n -> n.config.getOrElseNullable(androidx.compose.ui.semantics.SemanticsProperties.Text) { null }?.joinToString("")
                ?.takeIf { it in titles }?.let { it to n.boundsInRoot.top } }
            .sortedBy { it.second }.map { it.first }
        val carried = mutableListOf<String>()
        fun carry(handle: Int, by: Float, then: Long) {
            carried += drawn()[handle]
            compose.onAllNodesWithContentDescription("Hold to move", useUnmergedTree = true)[handle].performTouchInput {
                swipe(center, center + androidx.compose.ui.geometry.Offset(0f, by), durationMillis = 600)
            }
            settle(ms = then)
        }
        // A drop, another while the list is being read back, then one after that read lands.
        // The second brings a row to the top; the third carries the top row, which an out of
        // date read had put back to the one that was there before.
        for ((h, by, then) in listOf(Triple(0, 250f, 700L), Triple(5, -500f, 1900L), Triple(0, 250f, 3000L))) carry(h, by, then)
        house.playlistReadDelayMs = 0
        settle(ms = 5000)
        val house = synchronized(house.gudelaune) { house.gudelaune.map { house.title(it) } }
        val shown = drawn()
        val moves = this.house.asked.count { it == "POST /playlists/9/move" }
        val reads = this.house.asked.count { it == "GET /playlists/9" }
        org.junit.Assert.assertTrue("moves were sent: $moves, reads $reads", moves >= 3)
        org.junit.Assert.assertTrue("something is drawn", shown.size > 4)
        org.junit.Assert.assertEquals("the house has the order drawn", house.take(shown.size), shown)
        org.junit.Assert.assertEquals("each move took the song carried", carried.take(moves), this.house.movedOnList)
    }

    @Test fun manyDragsInASmallQueueKeepWorking() {
        startSignedIn()
        house.moveDelayMs = 150
        show { Shell() }
        settle(ms = 300)
        compose.onNodeWithContentDescription("Queue").performClick()
        settle(ms = 1000)
        fun order() = store.playback.now.value.queue!!.items.map { it.rowKey }
        val rnd = java.util.Random(7)
        val log = mutableListOf<String>()
        repeat(30) { n ->
            val before = order()
            val names = store.playback.now.value.queue!!.items.associate { it.name to it.rowKey }
            val screen = compose.onAllNodes(androidx.compose.ui.test.hasText("", substring = true), useUnmergedTree = true)
                .fetchSemanticsNodes().mapNotNull { nd -> nd.config.getOrElseNullable(androidx.compose.ui.semantics.SemanticsProperties.Text) { null }
                    ?.joinToString("")?.let { names[it] }?.let { it to nd.boundsInRoot.top } }
                .sortedBy { it.second }.map { it.first }.distinct()
            org.junit.Assert.assertEquals("the screen shows the queue's order before drag $n", before, screen)
            val h = rnd.nextInt(before.size)
            val rowsBelow = before.size - 1 - h
            val steps = if (rowsBelow == 0 || (h > 0 && rnd.nextBoolean())) -(1 + rnd.nextInt(h)) else 1 + rnd.nextInt(rowsBelow)
            val handles = compose.onAllNodesWithContentDescription("Hold to move", useUnmergedTree = true)
            val nodes = handles.fetchSemanticsNodes()
            // By where they are on screen: the tree's own order need not be.
            val byTop = nodes.indices.sortedBy { nodes[it].boundsInRoot.top }
            val rowH = nodes[byTop[1]].boundsInRoot.top - nodes[byTop[0]].boundsInRoot.top
            handles[byTop[h]].performTouchInput {
                swipe(center, center + androidx.compose.ui.geometry.Offset(0f, rowH * steps + (if (steps > 0) 0.3f else -0.3f) * rowH), durationMillis = 500)
            }
            settle(ms = if (n % 3 == 0) 100 else 700)
            val after = order()
            val key = before[h]
            log += "$n: $h by $steps -> ${after.indexOf(key)}"
            org.junit.Assert.assertEquals("others keep their order at drag $n: $log", before - key, after - key)
            org.junit.Assert.assertEquals("row $h carried $steps rows lands there, drag $n: $log", h + steps, after.indexOf(key))
        }
        settle(ms = 2000)
        val houseKeys = synchronized(house.tonight) { house.tonight.map { "i${it.second}" } }
        org.junit.Assert.assertEquals("the house has what is drawn", order(), houseKeys)
    }

    @Test fun coverTheme() {
        startSignedIn()
        store.prefs.setLiveChoice("queue_picker", "list")
        var tab by mutableStateOf("now")
        show(cover = true) {
            when (tab) {
                "now" -> NowPlayingScreen(onClose = {}, onQueue = {})
                else -> QueueScreen(overlay = 0.dp)
            }
        }
        settle(ms = 2500)
        shot("41-cover-now-playing")
        // Another song, another cover: the theme follows it.
        store.playback.jumpTo(4)
        // Held still, so nothing on screen moves for ever and the picture can be taken.
        store.playback.exo.pause()
        settle(ms = 2500)
        shot("42-cover-now-playing-next-song")
        // Paused, so the bars on the playing queue hold still for the picture.
        store.playback.exo.pause()
        settle(ms = 300)
        tab = "queue"
        settle(ms = 1000)
        shot("43-cover-queue-list-closed")
        compose.onNodeWithContentDescription("Show all queues").performClick()
        settle(ms = 800)
        shot("44-cover-queue-list-open")
    }

    @Test fun madeForYouCards() {
        startSignedIn()
        show { dance.duckduck.wetowl.ui.DiscoverScreen(PaddingValues()) }
        settle(ms = 2500)
        shot("45-made-for-you")
    }

    @Test fun miniPlayerSwipesToTheNextSongAndBack() {
        startSignedIn()
        show(cover = true) { Shell() }
        settle(ms = 2500)
        shot("47-cover-shell-tab-bar")
        val start = store.playback.now.value.row
        val name = store.playback.now.value.track!!.name
        compose.onAllNodesWithText(name).onLast().performTouchInput { swipeLeft() }
        settle(until = { store.playback.now.value.row != start }, ms = 3000)
        org.junit.Assert.assertEquals("swiped left: the next song", start + 1, store.playback.now.value.row)
        val next = store.playback.now.value.track!!.name
        compose.onAllNodesWithText(next).onLast().performTouchInput { swipeRight() }
        settle(until = { store.playback.now.value.row == start }, ms = 3000)
        org.junit.Assert.assertEquals("swiped right: back", start, store.playback.now.value.row)
    }

    @Test fun playlistPicker() {
        startSignedIn()
        val two = store.playback.now.value.queue!!.items.take(2)
        show { AddToPlaylistDialog(two) {} }
        settle(ms = 1200)
        shot("28-picker")
        compose.onNodeWithText("Driving").performClick()
        settle(ms = 400)
        compose.onNodeWithText("Autobahn").performClick()
        settle(ms = 400)
        shot("29-picker-folder-open")
    }

    @Test fun stopAfterASong() {
        startSignedIn()
        show { Shell() }
        settle(ms = 300)
        compose.onNodeWithContentDescription("Queue").performClick()
        settle(ms = 1000)
        val now = store.playback.now.value
        val playing = now.track!!
        // A row further down: marked, and the player not yet told to pause.
        val later = now.queue!!.items[now.row + 2]
        store.playback.stopAfter(later.rowKey)
        settle(ms = 400)
        org.junit.Assert.assertFalse(store.playback.exo.pauseAtEndOfMediaItems)
        shot("30-stop-after")
        // The song playing: the player pauses at its end.
        store.playback.stopAfter(playing.rowKey)
        org.junit.Assert.assertTrue(store.playback.exo.pauseAtEndOfMediaItems)
        store.playback.stopAfter(null)
        org.junit.Assert.assertFalse(store.playback.exo.pauseAtEndOfMediaItems)
    }

    @Test fun swipeRightPlaysNext() {
        startSignedIn()
        val t = store.playback.now.value.queue!!.items[4]
        show { androidx.compose.foundation.layout.Column { SongRow(t, onClick = {}) } }
        settle(ms = 400)
        val before = house.asked.size
        compose.onNodeWithText(t.name).performTouchInput { swipeRight() }
        settle(until = { house.asked.drop(before).any { it.startsWith("POST /queues/") } }, ms = 3000)
        org.junit.Assert.assertTrue("a swipe right asks the house to put it next: ${house.asked.drop(before)}",
            house.asked.drop(before).any { it.startsWith("POST /queues/") })
    }

    @Test fun tappingTheTabAgainResetsIt() {
        startSignedIn()
        show { Shell() }
        settle(ms = 300)
        compose.onNodeWithContentDescription("Library").performClick()
        settle(ms = 800)
        compose.onNodeWithText("Artists").performClick()
        settle(ms = 800)
        compose.onNodeWithContentDescription("Library").performClick()
        settle(ms = 1000)
        shot("31-library-again")
    }

    @Test fun playerSettings() {
        startSignedIn()
        show { PlayerSettingsScreen(PaddingValues(bottom = 24.dp)) }
        settle(ms = 500)
        shot("32-player-settings")
    }

    @Test fun seekBars() {
        startSignedIn()
        store.prefs.setLiveChoice("np_seekbar", "squiggle")
        show { NowPlayingScreen(onClose = {}, onQueue = {}) }
        settle(ms = 1000)
        shot("33-squiggle")
        store.prefs.setLiveChoice("np_seekbar", "solid")
        settle(ms = 500)
        shot("34-solid")
        store.prefs.setLiveChoice("np_seekbar", "wave")
    }

    @Test fun queueDenseAndAway() {
        startSignedIn()
        store.prefs.setLiveChoice("queue_rows", "dense")
        show { Shell() }
        settle(ms = 300)
        compose.onNodeWithContentDescription("Queue").performClick()
        settle(ms = 1000)
        shot("35-queue-dense")
        store.prefs.setLiveChoice("queue_rows", "roomy")
        settle(ms = 400)
        compose.onAllNodes(androidx.compose.ui.test.hasScrollToIndexAction()).onLast().performScrollToIndex(8)
        settle(ms = 800)
        shot("36-queue-away")
    }

    @Test fun squigglePlaying() {
        startSignedIn()
        store.prefs.setLiveChoice("np_seekbar", "squiggle")
        show {
            androidx.compose.foundation.layout.Box(Modifier.fillMaxSize().padding(24.dp)) {
                WaveBar(1, 0.6f, loading = false, modifier = Modifier.fillMaxWidth(), playing = true, onSeek = {}, onDone = {})
            }
        }
        settle(ms = 1500)
        shot("37-squiggle-playing")
        store.prefs.setLiveChoice("np_seekbar", "wave")
    }

    @Test fun seekBarSeeksWhereTouched() {
        startSignedIn()
        var version by androidx.compose.runtime.mutableIntStateOf(1)
        var at = -1f
        var doneWith = 0
        show {
            androidx.compose.foundation.layout.Box(Modifier.fillMaxSize().padding(24.dp)) {
                val v = version
                WaveBar(1, 0.1f, loading = false, modifier = Modifier.fillMaxWidth().testTag("bar"),
                    onSeek = { at = it }, onDone = { doneWith = v })
            }
        }
        settle(ms = 300)
        // Composed again, with a new "let go": the bar must use this one, not the first.
        version = 2
        settle(ms = 300)
        compose.onNodeWithTag("bar").performTouchInput { click(androidx.compose.ui.geometry.Offset(width * 0.75f, height / 2f)) }
        settle(ms = 300)
        org.junit.Assert.assertEquals(0.75f, at, 0.02f)
        org.junit.Assert.assertEquals("the newest handler is used", 2, doneWith)
    }

    @Test fun swipingTheShelfPlaysThatRecord() {
        startSignedIn()
        val now = store.playback.now.value
        val next = now.queue!!.items[now.row + 1]
        // The record would turn for as long as it plays, and a test waits for a still screen.
        store.prefs.setLiveFlag("np_record", false)
        show { NowPlayingScreen(onClose = {}, onQueue = {}) }
        settle(ms = 800)
        // Leftwards across the middle of the shelf: the next record comes to the middle.
        compose.onRoot().performTouchInput {
            swipe(androidx.compose.ui.geometry.Offset(width * 0.8f, height * 0.4f),
                androidx.compose.ui.geometry.Offset(width * 0.15f, height * 0.4f), durationMillis = 300)
        }
        // The test house's audio is not real, so the player moves on past it by itself: what is
        // checked is that the swipe went to exactly that record.
        val went = { store.playback.log.value.any { "(${next.rowKey})" in it } }
        settle(until = went, ms = 3000)
        org.junit.Assert.assertTrue("the swipe plays the record swiped to; log: ${store.playback.log.value.takeLast(6)}", went())
        settle(ms = 800)
        shot("38-shelf-after-swipe")
        store.prefs.setLiveFlag("np_record", true)
    }

    @Test fun recordBackInItsSleeve() {
        startSignedIn()
        show { NowPlayingScreen(onClose = {}, onQueue = {}) }
        settle(ms = 1500)
        compose.onRoot().performTouchInput { click(androidx.compose.ui.geometry.Offset(width / 2f, height * 0.45f)) }
        settle(ms = 1200)
        shot("39-record-in-sleeve")
    }

    @Test fun aPlaylistWithASongTwiceScrolls() {
        startSignedIn()
        show { PlaylistScreen(9, PaddingValues(bottom = 24.dp)) }
        settle(ms = 1200)
        // Down to the end and back: a song listed twice used to share its key and crash here.
        compose.onAllNodes(androidx.compose.ui.test.hasScrollToIndexAction()).onLast().performScrollToIndex(40)
        settle(ms = 600)
        compose.onAllNodes(androidx.compose.ui.test.hasScrollToIndexAction()).onLast().performScrollToIndex(0)
        settle(ms = 600)
        shot("40-playlist-twice")
    }

    @Test fun peopleTab() {
        startSignedIn()
        show { Shell() }
        settle(ms = 300)
        compose.onNodeWithContentDescription("People").performClick()
        settle(ms = 1500)
        shot("25-people")
    }

    @Test fun personPage() {
        startSignedIn()
        show { PersonScreen(7, PaddingValues(bottom = 24.dp)) }
        settle(ms = 1500)
        shot("26-person")
    }

    @Test fun playlist() {
        startSignedIn()
        show { PlaylistScreen(2, PaddingValues(bottom = 24.dp)) }
        settle(ms = 1500)
        shot("05-playlist")
    }

    @Test fun artist() {
        startSignedIn()
        show { ArtistScreen("Maara", null, PaddingValues(bottom = 24.dp)) }
        settle(ms = 1500)
        shot("06-artist")
    }

    @Test fun album() {
        startSignedIn()
        show { AlbumScreen("Concrete Bloom", "Hollow Sun", null, PaddingValues(bottom = 24.dp)) }
        settle(ms = 1500)
        shot("07-album")
    }

    @Test fun nowPlaying() {
        startSignedIn()
        show { NowPlayingScreen(onClose = {}, onQueue = {}) }
        settle(ms = 1000)
        shot("08-now-playing")
    }

    @Test fun queue() {
        startSignedIn()
        show { QueueScreen(overlay = 24.dp) }
        settle(ms = 1200)
        shot("09-queue")
    }

    @Test fun queuePreview() {
        startSignedIn()
        show { QueueScreen(overlay = 24.dp) }
        settle(ms = 800)
        compose.onNodeWithText("Gym · 3").performClick()
        settle(until = { house.asked.contains("GET /queues/2") }, ms = 3000)
        settle(ms = 600)
        shot("10-queue-preview")
        // Looking is not playing.
        check(store.playback.now.value.queue?.id == 1) { "looking at Gym must not put it on" }
    }

    @Test fun settings() {
        startSignedIn()
        show { SettingsScreen(PaddingValues(bottom = 24.dp)) }
        settle(ms = 500)
        shot("11-settings")
    }

    @Test fun stats() {
        startSignedIn()
        show { StatsScreen(PaddingValues(bottom = 24.dp)) }
        settle(until = { house.asked.any { it.startsWith("GET /library/stats") } }, ms = 3000)
        settle(ms = 600)
        shot("12-stats")
    }

    @Test fun history() {
        startSignedIn()
        show { HistoryScreen(PaddingValues(bottom = 24.dp)) }
        settle(ms = 1200)
        shot("13-history")
    }

    @Test fun folder() {
        startSignedIn()
        show { FolderScreen(7, PaddingValues(bottom = 24.dp)) }
        settle(ms = 1200)
        shot("14-folder")
    }

    @Test fun playlistMenu() {
        startSignedIn()
        show { PlaylistScreen(2, PaddingValues(bottom = 24.dp)) }
        settle(ms = 1200)
        compose.onNodeWithContentDescription("Playlist options").performClick()
        settle(ms = 800)
        shot("15-playlist-menu")
    }

    @Test fun discover() {
        startSignedIn()
        show { DiscoverScreen(PaddingValues(bottom = 24.dp)) }
        settle(until = { house.asked.any { it.startsWith("GET /discover") } }, ms = 3000)
        settle(ms = 800)
        shot("16-discover")
    }

    @Test fun nowPlayingWords() {
        startSignedIn()
        show { NowPlayingScreen(onClose = {}, onQueue = {}) }
        settle(ms = 600)
        compose.onNodeWithContentDescription("Words").performClick()
        settle(ms = 1200)
        shot("17-words")
    }

    @Test fun devices() {
        startSignedIn()
        show { DevicesSheet {} }
        settle(until = { store.devices.value.isNotEmpty() }, ms = 3000)
        settle(ms = 800)
        shot("18-devices")
    }

    @Test fun sleeve() {
        startSignedIn()
        show { NowPlayingScreen(onClose = {}, onQueue = {}) }
        settle(ms = 600)
        compose.onNodeWithContentDescription("More").performClick()
        settle(ms = 400)
        compose.onNodeWithText("Draw on the sleeve").performClick()
        settle(until = { house.asked.any { it.endsWith("/marks") } }, ms = 3000)
        settle(ms = 600)
        shot("19-sleeve")
    }

    @Test fun cards() {
        startSignedIn()
        show { CardsScreen(PaddingValues(bottom = 24.dp)) }
        settle(until = { house.asked.any { it.startsWith("GET /discover/cards/") } }, ms = 4000)
        settle(ms = 800)
        shot("20-cards")
    }
}
