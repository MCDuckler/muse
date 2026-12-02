package dance.duckduck.wetowl.ui

import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.ui.draw.clip
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.statusBarsPadding
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.rounded.ArrowBack
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.RadioButton
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.unit.dp
import dance.duckduck.wetowl.ui.theme.TonalCard

/** The ways the seek bar can be drawn. */
val SEEK_BARS = listOf(
    "wave" to ("The song's shape" to "A bar for each moment, as loud as it is"),
    "squiggle" to ("Squiggle" to "A wavy line that moves while the music plays"),
    "solid" to ("Solid" to "A plain filled line"),
)

/** How Now playing looks: the seek bar, and what stands on the stage. */
@Composable
fun PlayerSettingsScreen(bottom: PaddingValues) {
    val store = LocalStore.current
    val go = LocalGo.current
    Column(Modifier.verticalScroll(rememberScrollState()).statusBarsPadding().padding(bottom = bottom.calculateBottomPadding())) {
        Row(Modifier.padding(start = 4.dp, top = 4.dp), verticalAlignment = Alignment.CenterVertically) {
            IconButton(onClick = go::back) { Icon(Icons.AutoMirrored.Rounded.ArrowBack, "Back") }
            Text("Now playing", style = MaterialTheme.typography.titleLarge)
        }
        SectionLabel("Seek bar")
        TonalCard(Modifier.fillMaxWidth().padding(horizontal = 18.dp), corner = 26.dp) {
            ChoiceList("np_seekbar", "wave", SEEK_BARS)
        }
        SectionLabel("Colour wash")
        TonalCard(Modifier.fillMaxWidth().padding(horizontal = 18.dp), corner = 26.dp) {
            WashControls()
        }
        SectionLabel("The stage")
        TonalCard(Modifier.fillMaxWidth().padding(horizontal = 18.dp), corner = 26.dp) {
            Column(Modifier.padding(vertical = 6.dp)) {
                LiveSwitch("np_record", "The record and its arm", "Turning behind the cover while it plays")
                LiveSwitch("np_neighbours", "The covers either side", "What played before and what comes next")
                LiveSwitch("np_reflections", "Reflections", "The covers standing on a shine")
            }
        }
    }
}

/** The colour behind Now playing: a preview of it with the song playing, and its two sliders. */
@Composable
private fun WashControls() {
    val store = LocalStore.current
    val now by store.playback.now.collectAsState()
    val colour by store.prefs.liveNumber(WASH_COLOUR, WASH_COLOUR_DEFAULT).collectAsState()
    val bright by store.prefs.liveNumber(WASH_BRIGHT, WASH_BRIGHT_DEFAULT).collectAsState()
    val scheme = MaterialTheme.colorScheme
    val cover = parseHex(now.track?.coverColor) ?: scheme.primary
    Column(Modifier.padding(horizontal = 16.dp, vertical = 12.dp)) {
        androidx.compose.foundation.layout.Box(Modifier.fillMaxWidth().height(88.dp)
            .clip(RoundedCornerShape(18.dp))
            .background(washBrush(scheme.background, cover, colour, bright)))
        WashSlider("Colour", "How much of the cover's colour", colour, 0f..2f) {
            store.prefs.setLiveNumber(WASH_COLOUR, it)
        }
        WashSlider("Brightness", "How strongly it shows", bright, 0f..1f) {
            store.prefs.setLiveNumber(WASH_BRIGHT, it)
        }
        androidx.compose.material3.TextButton(onClick = {
            store.prefs.setLiveNumber(WASH_COLOUR, WASH_COLOUR_DEFAULT)
            store.prefs.setLiveNumber(WASH_BRIGHT, WASH_BRIGHT_DEFAULT)
        }, modifier = Modifier.align(Alignment.End)) { Text("Reset") }
    }
}

@Composable
private fun WashSlider(label: String, what: String, value: Float, range: ClosedFloatingPointRange<Float>, set: (Float) -> Unit) {
    Row(Modifier.fillMaxWidth().padding(top = 12.dp), verticalAlignment = Alignment.CenterVertically) {
        Column(Modifier.weight(1f)) {
            Text(label, style = MaterialTheme.typography.titleSmall)
            Text(what, style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant)
        }
        Text("${(value * 100).toInt()}%", style = MaterialTheme.typography.labelLarge,
            color = MaterialTheme.colorScheme.onSurfaceVariant)
    }
    androidx.compose.material3.Slider(value, set, valueRange = range)
}

/** One of a few ways, picked with a radio button; taken up wherever it is shown, at once. */
@Composable
internal fun ChoiceList(key: String, default: String, options: List<Pair<String, Pair<String, String>>>) {
    val store = LocalStore.current
    val chosen by store.prefs.liveChoice(key, default).collectAsState()
    Column(Modifier.padding(vertical = 6.dp)) {
        for ((k, words) in options) {
            Row(Modifier.fillMaxWidth().clickable { store.prefs.setLiveChoice(key, k) }
                .padding(horizontal = 10.dp, vertical = 6.dp), verticalAlignment = Alignment.CenterVertically) {
                RadioButton(chosen == k, { store.prefs.setLiveChoice(key, k) })
                Spacer(Modifier.width(6.dp))
                Column(Modifier.weight(1f)) {
                    Text(words.first, style = MaterialTheme.typography.titleSmall)
                    Text(words.second, style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant)
                }
            }
        }
    }
}
