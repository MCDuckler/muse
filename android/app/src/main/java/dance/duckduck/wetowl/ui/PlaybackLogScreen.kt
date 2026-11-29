package dance.duckduck.wetowl.ui

import androidx.compose.ui.Alignment
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.ui.draw.clip
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.Row
import androidx.compose.runtime.setValue
import androidx.compose.runtime.remember
import androidx.compose.runtime.mutableStateOf
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.text.selection.SelectionContainer
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import dance.duckduck.wetowl.BuildConfig
import dance.duckduck.wetowl.core.sendPlaybackLog

/** What the player did, in order — for the minute the screen was off when it stopped. */
@Composable
fun PlaybackLogScreen(bottom: PaddingValues) {
    val store = LocalStore.current
    val lines by store.playback.log.collectAsState()
    val context = androidx.compose.ui.platform.LocalContext.current
    val crashFile = remember { java.io.File(context.filesDir, dance.duckduck.wetowl.CRASH_FILE) }
    var crash by remember { mutableStateOf(crashFile.takeIf { it.exists() }?.readText()) }
    val clipboard = androidx.compose.ui.platform.LocalClipboardManager.current
    Column(Modifier.fillMaxSize()) {
        PageBar("Playback log", "${lines.size} lines since the app started") {
            TextButton(enabled = lines.isNotEmpty(), onClick = {
                store.launch {
                    store.api.sendPlaybackLog(store.device, "${BuildConfig.VERSION_NAME} ${BuildConfig.BUILD_STAMP}", lines)
                    store.playback.notes.tryEmit("Sent to the house")
                }
            }) { Text("Send") }
            TextButton(onClick = {
                clipboard.setText(androidx.compose.ui.text.AnnotatedString(
                    (crash?.let { it + "\n\n--- since this start ---\n" } ?: "") + lines.joinToString("\n")))
                store.playback.notes.tryEmit("Copied — paste it anywhere")
            }) { Text("Copy") }
        }
        // The last time the app closed on its own: what it said, ready to copy.
        crash?.let { text ->
            Column(Modifier.padding(horizontal = 16.dp, vertical = 6.dp).fillMaxWidth()
                .clip(RoundedCornerShape(16.dp)).background(MaterialTheme.colorScheme.errorContainer).padding(12.dp)) {
                Row(verticalAlignment = Alignment.CenterVertically) {
                    Text("The app closed on its own", style = MaterialTheme.typography.titleSmall,
                        color = MaterialTheme.colorScheme.onErrorContainer, modifier = Modifier.weight(1f))
                    TextButton(onClick = { crashFile.delete(); crash = null }) { Text("Clear") }
                }
                SelectionContainer {
                    Text(text.lines().take(14).joinToString("\n"), fontFamily = FontFamily.Monospace, fontSize = 10.sp,
                        color = MaterialTheme.colorScheme.onErrorContainer)
                }
            }
        }
        SelectionContainer {
            LazyColumn(contentPadding = PaddingValues(start = 16.dp, end = 16.dp, bottom = bottom.calculateBottomPadding())) {
                items(lines.reversed()) { l ->
                    Text(l, fontFamily = FontFamily.Monospace, fontSize = 11.sp, modifier = Modifier.padding(vertical = 2.dp),
                        color = if ("ERROR" in l) MaterialTheme.colorScheme.error else MaterialTheme.colorScheme.onSurfaceVariant)
                }
            }
        }
    }
}
