package dance.duckduck.wetowl.ui

import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.rounded.Favorite
import androidx.compose.material.icons.rounded.PlayArrow
import androidx.compose.material.icons.rounded.Shuffle
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.tooling.preview.Preview
import androidx.compose.ui.tooling.preview.PreviewParameter
import androidx.compose.ui.tooling.preview.PreviewParameterProvider
import androidx.compose.ui.unit.dp
import dance.duckduck.wetowl.Store
import dance.duckduck.wetowl.Tab
import dance.duckduck.wetowl.TabBar
import dance.duckduck.wetowl.core.Accent
import dance.duckduck.wetowl.core.MadeList
import dance.duckduck.wetowl.core.QueueState
import dance.duckduck.wetowl.core.Track
import dance.duckduck.wetowl.ui.theme.CoverColor
import dance.duckduck.wetowl.ui.theme.RoundButton
import dance.duckduck.wetowl.ui.theme.TonalCard
import dance.duckduck.wetowl.ui.theme.WetOwlTheme

/*
 * Previews for Android Studio: open this file (or any file with @Preview in it) and pick
 * "Split" or "Design" at the top right. Each preview draws the app's real composables with
 * made-up songs, in the app's theme, without a phone and without the house. Change a
 * composable, and the preview follows (Live Edit for small changes; "Build & Refresh"
 * otherwise). The interactive mode (the hand icon on a preview) lets you tap and swipe.
 *
 * Debug builds only: none of this is in the app people install.
 */

/** Songs to fill rows with. No covers to fetch, so each draws its own colour. */
internal val sampleTracks = listOf(
    Track(1, "Strobe Garden", artists = listOf("Ibis Vale"), album = "Low Tide Atlas", durationMs = 274_000, state = "ready", coverColor = "#d0573f", streamUrl = "x", itemId = 1),
    Track(2, "Night Bus to Kreuzberg", artists = listOf("Hollow Sun"), album = "Concrete Bloom", durationMs = 318_000, state = "ready", coverColor = "#8a4fd6", streamUrl = "x", itemId = 2),
    Track(3, "Velvet Static", artists = listOf("Maara", "FJAAK"), album = "Hear Me Neigh", durationMs = 396_000, state = "ready", coverColor = "#d6a24f", streamUrl = "x", itemId = 3),
    Track(4, "Pale Machines", artists = listOf("Ibis Vale"), album = "Low Tide Atlas", durationMs = 241_000, state = "ready", coverColor = "#3f7fd0", streamUrl = "x", itemId = 4),
    Track(5, "Cold Coffee Sunrise", artists = listOf("Lune Ferrari"), album = "Mornings", durationMs = 205_000, state = "pending", coverColor = "#c6d64f", itemId = 5),
    Track(6, "Surveillance", artists = listOf("FJAAK"), album = "Surveillance", durationMs = 360_000, state = "ready", coverColor = "#d64f86", streamUrl = "x", itemId = 6),
    Track(7, "Half Light", artists = listOf("Hollow Sun"), album = "Concrete Bloom", durationMs = 262_000, state = "failed", coverColor = "#d67a4f", itemId = 7),
)

private object NoWhere : Go {
    override fun artist(name: String, act: String?) {}
    override fun album(name: String?, artist: String?, remoteId: String?) {}
    override fun playlist(id: Int) {}
    override fun queue() {}
    override fun settings() {}
    override fun back() {}
    override fun web(url: String) {}
    override fun open(route: String) {}
}

/** One for every preview: two would both claim the folder songs are kept in. */
private var previewStore: Store? = null

/**
 * The app's surroundings for a preview: its theme (any accent, or a cover's colours), a
 * store that talks to no house, and navigation that goes nowhere.
 */
@Composable
internal fun PreviewFrame(accent: Accent = Accent.EMBER, cover: CoverColor.Seed? = null, content: @Composable () -> Unit) {
    val context = LocalContext.current
    val store = remember { previewStore ?: Store(context.applicationContext).also { previewStore = it } }
    WetOwlTheme(accent, cover) {
        CompositionLocalProvider(LocalStore provides store, LocalGo provides NoWhere) {
            Box(Modifier.background(MaterialTheme.colorScheme.background)) { content() }
        }
    }
}

// ---------------------------------------------------------------- rows

@Preview(name = "Song rows", widthDp = 411, showBackground = true, backgroundColor = 0xFF111316)
@Composable
internal fun SongRowsPreview() = PreviewFrame {
    Column(Modifier.padding(8.dp)) {
        SongRow(sampleTracks[0], onClick = {})
        SongRow(sampleTracks[1], onClick = {}, lit = true)
        SongRow(sampleTracks[2], onClick = {}, showLength = true)
        SongRow(sampleTracks[4], onClick = {})
        SongRow(sampleTracks[6], onClick = {})
    }
}

@Preview(name = "Song rows, compact and dense", widthDp = 411, showBackground = true, backgroundColor = 0xFF111316)
@Composable
internal fun SongRowDensitiesPreview() = PreviewFrame {
    Column(Modifier.padding(8.dp)) {
        for (d in 0..2) SongRow(sampleTracks[d + 1], onClick = {}, density = d, showLength = true)
    }
}

@Preview(name = "A queue", widthDp = 411, heightDp = 640, showBackground = true, backgroundColor = 0xFF111316)
@Composable
internal fun QueueListPreview() = PreviewFrame {
    QueueList(rows = sampleTracks, litRow = 1, overlay = 0.dp, onTap = {}, onMove = { _, _ -> }, onRemove = {})
}

@Preview(name = "Several songs carried as one", widthDp = 411, showBackground = true, backgroundColor = 0xFF111316)
@Composable
internal fun BundlePreview() = PreviewFrame {
    Box(Modifier.padding(8.dp).fillMaxWidth().height(72.dp)) { Bundle(sampleTracks.take(4), 0, Modifier.fillMaxSize()) }
}

// ---------------------------------------------------------------- queues

private fun sampleQueue(id: Int, name: String, n: Int) = QueueState(id, name, total = n, items = sampleTracks.take(n.coerceAtMost(sampleTracks.size)))

@Preview(name = "Queue pills", widthDp = 411, showBackground = true, backgroundColor = 0xFF111316)
@Composable
internal fun QueuePillsPreview() = PreviewFrame {
    Row(Modifier.padding(12.dp), horizontalArrangement = Arrangement.spacedBy(8.dp)) {
        QueuePill(sampleQueue(1, "Tonight", 9), selected = true, playingNow = true, isPlayingQueue = true, onTap = {}, onRename = {}, onLooked = {})
        QueuePill(sampleQueue(2, "Gym", 3), selected = false, playingNow = true, isPlayingQueue = false, onTap = {}, onRename = {}, onLooked = {})
        QueuePill(sampleQueue(3, "Sunday", 2), selected = false, playingNow = false, isPlayingQueue = false, onTap = {}, onRename = {}, onLooked = {})
    }
}

@Preview(name = "Playing bars", showBackground = true, backgroundColor = 0xFF111316)
@Composable
internal fun PlayingBarsPreview() = PreviewFrame {
    Row(Modifier.padding(16.dp), horizontalArrangement = Arrangement.spacedBy(16.dp)) {
        PlayingBars(true, MaterialTheme.colorScheme.primary, 28.dp)
        PlayingBars(false, MaterialTheme.colorScheme.primary, 28.dp)
    }
}

// ---------------------------------------------------------------- bars and cards

@Preview(name = "Tab bar", widthDp = 411, showBackground = true, backgroundColor = 0xFF111316)
@Composable
internal fun TabBarPreview() = PreviewFrame {
    // Tap the tabs in the interactive preview to watch the well slide.
    var tab by remember { mutableStateOf(Tab.HOME) }
    Box(Modifier.padding(top = 8.dp)) { TabBar(tab.route, tab) { tab = it } }
}

@Preview(name = "Made for you cards", widthDp = 411, showBackground = true, backgroundColor = 0xFF111316)
@Composable
internal fun MadeCardsPreview() = PreviewFrame {
    Row(Modifier.padding(12.dp), horizontalArrangement = Arrangement.spacedBy(12.dp)) {
        MadeCard(MadeList("daily:1", "Daily mix 1", "Maara, Hollow Sun, FJAAK and more", 30, 120, "mix", sampleTracks.take(4)))
        MadeCard(MadeList("weekly", "This week's finds", "Songs you have not got, out of what you have been playing.", 30, 110, "weekly", sampleTracks.drop(2)))
    }
}

@Preview(name = "Buttons and cards", widthDp = 411, showBackground = true, backgroundColor = 0xFF111316)
@Composable
internal fun ButtonsPreview() = PreviewFrame {
    Column(Modifier.padding(16.dp), verticalArrangement = Arrangement.spacedBy(12.dp)) {
        Row(horizontalArrangement = Arrangement.spacedBy(12.dp)) {
            RoundButton(Icons.Rounded.PlayArrow, "Play", {}, accent = true)
            RoundButton(Icons.Rounded.Shuffle, "Shuffle", {}, active = true)
            RoundButton(Icons.Rounded.Favorite, "Like", {})
        }
        TonalCard(Modifier.fillMaxWidth()) {
            Text("A tonal card", Modifier.padding(18.dp), style = MaterialTheme.typography.titleMedium)
        }
    }
}

// ---------------------------------------------------------------- colours

private class Accents : PreviewParameterProvider<Accent> {
    override val values = Accent.entries.filter { it != Accent.WALLPAPER && it != Accent.COVER }.asSequence()
}

/** Every accent, one preview each: the same few things in each, to compare. */
@Preview(name = "Accent", widthDp = 411, showBackground = true, backgroundColor = 0xFF111316)
@Composable
internal fun AccentPreview(@PreviewParameter(Accents::class) accent: Accent) = PreviewFrame(accent) {
    ThemeSample(accent.label)
}

private class Hues : PreviewParameterProvider<Float> {
    override val values = sequenceOf(25f, 70f, 110f, 150f, 200f, 260f, 310f)
}

/** The cover theme at a spread of hues, as a vivid cover would give it. */
@Preview(name = "Cover theme", widthDp = 411, showBackground = true, backgroundColor = 0xFF111316)
@Composable
internal fun CoverThemePreview(@PreviewParameter(Hues::class) hue: Float) =
    PreviewFrame(Accent.COVER, CoverColor.Seed(0.72f, 0.17f, hue)) { ThemeSample("Cover, hue ${hue.toInt()}°") }

@Composable
private fun ThemeSample(label: String) {
    val s = MaterialTheme.colorScheme
    Column(Modifier.padding(12.dp), verticalArrangement = Arrangement.spacedBy(10.dp)) {
        Row(horizontalArrangement = Arrangement.spacedBy(6.dp)) {
            for (c in listOf(s.primary, s.primaryContainer, s.secondary, s.secondaryContainer, s.tertiary, s.surfaceContainerHigh)) {
                Box(Modifier.size(28.dp).clip(CircleShape).background(c))
            }
            Spacer(Modifier.width(6.dp))
            Text(label, style = MaterialTheme.typography.labelLarge, color = s.onSurfaceVariant)
        }
        TabBar(Tab.QUEUE.route, Tab.QUEUE) {}
        SongRow(sampleTracks[1], onClick = {}, lit = true)
    }
}
