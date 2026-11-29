package dance.duckduck.wetowl.ui

import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.navigationBarsPadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.LazyRow
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.rounded.Close
import androidx.compose.material.icons.rounded.Groups
import androidx.compose.material.icons.rounded.PersonAdd
import androidx.compose.material.icons.rounded.Share
import androidx.compose.material3.Button
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.FilledTonalButton
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.ModalBottomSheet
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import dance.duckduck.wetowl.core.ApiError
import dance.duckduck.wetowl.core.Person
import dance.duckduck.wetowl.core.PersonPage
import dance.duckduck.wetowl.core.Playlist
import dance.duckduck.wetowl.core.REACTIONS
import dance.duckduck.wetowl.core.RunningJam
import dance.duckduck.wetowl.core.inviteToJam
import dance.duckduck.wetowl.core.jamPeople
import dance.duckduck.wetowl.core.people
import dance.duckduck.wetowl.core.person
import dance.duckduck.wetowl.core.react
import dance.duckduck.wetowl.core.removeFromJam
import dance.duckduck.wetowl.core.runningJams
import dance.duckduck.wetowl.core.theirLibrary
import dance.duckduck.wetowl.core.theirPlaylists
import dance.duckduck.wetowl.ui.theme.tonal

@Composable
fun Avatar(name: String, url: String?, size: androidx.compose.ui.unit.Dp, online: Boolean = false) {
    val store = LocalStore.current
    Box {
        if (url != null) Artwork(store.api.absolute(url), size, corner = size / 2)
        else Box(Modifier.size(size).clip(CircleShape).background(MaterialTheme.colorScheme.secondaryContainer),
            contentAlignment = Alignment.Center) {
            Text(name.take(1).uppercase(), style = MaterialTheme.typography.titleMedium,
                color = MaterialTheme.colorScheme.onSecondaryContainer)
        }
        if (online) Box(Modifier.align(Alignment.BottomEnd).size(size / 4).clip(CircleShape)
            .background(MaterialTheme.colorScheme.primary))
    }
}

/** Listening together: start one from this queue, join one, or run the one you are in. */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun JamSheet(onDismiss: () -> Unit) {
    val store = LocalStore.current
    val context = LocalContext.current
    val jam by store.jams.jam.collectAsState()
    val now by store.playback.now.collectAsState()
    var code by remember { mutableStateOf("") }
    var running by remember { mutableStateOf<List<RunningJam>>(emptyList()) }
    var invitable by remember { mutableStateOf<List<Pair<Int, String>>>(emptyList()) }
    var busy by remember { mutableStateOf(false) }
    LaunchedEffect(jam?.id) {
        if (jam == null) runCatching { running = store.api.runningJams() }
        else if (jam?.isHost == true) runCatching { invitable = store.api.jamPeople() }
    }
    fun go(block: suspend () -> Unit) { busy = true; store.launch { try { block() } finally { busy = false } } }
    ModalBottomSheet(onDismissRequest = onDismiss, containerColor = MaterialTheme.colorScheme.surfaceContainerHigh) {
        Column(Modifier.navigationBarsPadding().padding(horizontal = 24.dp).padding(bottom = 16.dp)) {
            val j = jam
            if (j == null) {
                Text("Listen together", style = MaterialTheme.typography.titleLarge)
                Text("Open this queue to people on the house. Everyone hears the same song at the same moment, adds to it, and works the buttons.",
                    style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant,
                    modifier = Modifier.padding(vertical = 6.dp))
                Button(enabled = !busy && now.queue != null && !store.playback.isLocal, onClick = {
                    go { store.jams.start(now.queue!!.id) }
                }, modifier = Modifier.fillMaxWidth()) { Text("Start a jam with ${now.queue?.name ?: "this queue"}") }
                HorizontalDivider(Modifier.padding(vertical = 14.dp), color = MaterialTheme.colorScheme.outlineVariant)
                Row(verticalAlignment = Alignment.CenterVertically) {
                    OutlinedTextField(code, { code = it.uppercase().take(8) }, label = { Text("A code") }, singleLine = true,
                        modifier = Modifier.weight(1f))
                    Spacer(Modifier.width(10.dp))
                    FilledTonalButton(enabled = !busy && code.length >= 3, onClick = { go { store.jams.join(code); onDismiss() } }) { Text("Join") }
                }
                if (running.isNotEmpty()) {
                    Text("RUNNING NOW", style = dance.duckduck.wetowl.ui.theme.Kicker, color = MaterialTheme.colorScheme.onSurfaceVariant,
                        modifier = Modifier.padding(top = 18.dp, bottom = 6.dp))
                    LazyColumn(Modifier.heightIn(max = 260.dp)) {
                        items(running, key = { it.id }) { r ->
                            Row(Modifier.fillMaxWidth().clip(androidx.compose.foundation.shape.RoundedCornerShape(14.dp))
                                .clickable { go { store.jams.join(r.code); onDismiss() } }.padding(vertical = 8.dp),
                                verticalAlignment = Alignment.CenterVertically) {
                                Avatar(r.host, null, 40.dp)
                                Spacer(Modifier.width(12.dp))
                                Column(Modifier.weight(1f)) {
                                    Text("${r.host}'s jam · ${r.listening} listening", style = MaterialTheme.typography.titleSmall)
                                    Text(listOfNotNull(r.playing, r.by).joinToString(" · ").ifBlank { r.queue ?: "" },
                                        style = MaterialTheme.typography.bodySmall, maxLines = 1, overflow = TextOverflow.Ellipsis,
                                        color = MaterialTheme.colorScheme.onSurfaceVariant)
                                }
                                Text(if (r.joined) "Back in" else "Join", color = MaterialTheme.colorScheme.primary,
                                    style = MaterialTheme.typography.labelLarge)
                            }
                        }
                    }
                }
            } else {
                Text(j.title, style = MaterialTheme.typography.titleLarge)
                Text(if (j.listening <= 1) "Just you so far" else "${j.listening} listening",
                    style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant)
                Row(Modifier.fillMaxWidth().padding(vertical = 14.dp).tonal(corner = 20.dp, color = MaterialTheme.colorScheme.surfaceContainerHighest)
                    .padding(16.dp), verticalAlignment = Alignment.CenterVertically) {
                    Column(Modifier.weight(1f)) {
                        Text("CODE", style = dance.duckduck.wetowl.ui.theme.Kicker, color = MaterialTheme.colorScheme.onSurfaceVariant)
                        Text(j.code, style = MaterialTheme.typography.displaySmall.copy(fontFamily = FontFamily.Monospace),
                            color = MaterialTheme.colorScheme.primary)
                    }
                    IconButton(onClick = {
                        val send = android.content.Intent(android.content.Intent.ACTION_SEND).setType("text/plain")
                            .putExtra(android.content.Intent.EXTRA_TEXT, "Listen with me on WetOwl — jam code ${j.code}")
                        context.startActivity(android.content.Intent.createChooser(send, "Share the code"))
                    }) { Icon(Icons.Rounded.Share, "Share the code") }
                }
                j.members.forEach { m ->
                    Row(Modifier.fillMaxWidth().padding(vertical = 4.dp), verticalAlignment = Alignment.CenterVertically) {
                        Avatar(m.name, null, 36.dp, online = m.online)
                        Spacer(Modifier.width(12.dp))
                        Text(m.name + if (m.host) " · host" else "", style = MaterialTheme.typography.bodyLarge, modifier = Modifier.weight(1f))
                        if (j.isHost && !m.host) IconButton(onClick = { go { store.api.removeFromJam(j.id, m.userId); store.jams.refresh() } }) {
                            Icon(Icons.Rounded.Close, "Remove ${m.name}")
                        }
                    }
                }
                val out = invitable.filter { (id, _) -> j.members.none { it.userId == id } }
                if (j.isHost && out.isNotEmpty()) {
                    Text("INVITE", style = dance.duckduck.wetowl.ui.theme.Kicker, color = MaterialTheme.colorScheme.onSurfaceVariant,
                        modifier = Modifier.padding(top = 12.dp, bottom = 4.dp))
                    LazyRow(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                        items(out, key = { it.first }) { (id, name) ->
                            androidx.compose.material3.AssistChip(onClick = { go { store.api.inviteToJam(j.id, id); store.jams.refresh() } },
                                label = { Text(name) }, leadingIcon = { Icon(Icons.Rounded.PersonAdd, null, Modifier.size(16.dp)) })
                        }
                    }
                }
                OutlinedButton(enabled = !busy, onClick = { go { store.jams.leave(); onDismiss() } },
                    modifier = Modifier.fillMaxWidth().padding(top = 16.dp)) {
                    Text(if (j.isHost) "End the jam" else "Leave", color = MaterialTheme.colorScheme.error)
                }
            }
        }
    }
}

/** In a jam: said along the top of the queue and home, with the code. */
@Composable
fun JamBanner(modifier: Modifier = Modifier, onOpen: () -> Unit) {
    val store = LocalStore.current
    val j = store.jams.jam.collectAsState().value ?: return
    Row(modifier.fillMaxWidth().padding(horizontal = 18.dp, vertical = 6.dp)
        .tonal(corner = 18.dp, color = MaterialTheme.colorScheme.primaryContainer)
        .clickable(onClick = onOpen).padding(horizontal = 14.dp, vertical = 10.dp), verticalAlignment = Alignment.CenterVertically) {
        Icon(Icons.Rounded.Groups, null, tint = MaterialTheme.colorScheme.primary)
        Spacer(Modifier.width(12.dp))
        Column(Modifier.weight(1f)) {
            Text(j.title, style = MaterialTheme.typography.labelLarge, color = MaterialTheme.colorScheme.onPrimaryContainer)
            Text("${j.listening} listening · code ${j.code}", style = MaterialTheme.typography.bodySmall,
                color = MaterialTheme.colorScheme.onPrimaryContainer.copy(alpha = 0.8f))
        }
    }
}
