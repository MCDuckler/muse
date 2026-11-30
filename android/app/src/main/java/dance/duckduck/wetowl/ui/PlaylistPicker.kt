package dance.duckduck.wetowl.ui

import kotlinx.coroutines.launch
import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.navigationBarsPadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.rounded.Add
import androidx.compose.material.icons.rounded.ExpandMore
import androidx.compose.material.icons.rounded.Favorite
import androidx.compose.material3.Button
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.ModalBottomSheet
import androidx.compose.material3.Text
import androidx.compose.material3.TriStateCheckbox
import androidx.compose.material3.rememberModalBottomSheetState
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateMapOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.rotate
import androidx.compose.ui.state.ToggleableState
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import dance.duckduck.wetowl.core.Playlist
import dance.duckduck.wetowl.core.Track
import dance.duckduck.wetowl.core.playlistsHolding
import dance.duckduck.wetowl.core.removeFromPlaylist

/**
 * Which playlists these songs are on, ticked: put them on several at once, or take them
 * off. Each list's box says whether it holds all of them, none, or some (a dash); a tap
 * flips it, and Save does every change together. Folders are headings that start
 * closed, saying how many lists in them are ticked. A port of Flutter's playlist picker.
 */
/** Which lists held these songs when last asked, by the songs: shown at once next time. */
private val heldCache = java.util.Collections.synchronizedMap(object : LinkedHashMap<List<Int>, Map<Int, Int>>(32, 0.75f, true) {
    override fun removeEldestEntry(eldest: MutableMap.MutableEntry<List<Int>, Map<Int, Int>>?) = size > 64
})

@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun AddToPlaylistDialog(songs: List<Track>, onDone: () -> Unit) {
    val store = LocalStore.current
    // Fixed when it opens, whatever the screen behind it goes on to show.
    val tracks = remember { songs }
    val lists by store.playlists.collectAsState()
    val folders by store.folders.collectAsState()
    // How many of the songs each list already has; what was asked for, by list.
    var held by remember { mutableStateOf(heldCache[tracks.map { it.id }]) }
    val wanted = remember { mutableStateMapOf<Int, Boolean>() }
    val open = remember { mutableStateMapOf<Int, Boolean>() }
    var saving by remember { mutableStateOf(false) }
    var naming by remember { mutableStateOf(false) }
    val ids = tracks.map { it.id }
    LaunchedEffect(Unit) {
        // Both at once rather than one after the other; the ticks from the last time these
        // songs were asked about show straight away, and are put right when the answer comes.
        launch { store.refreshPlaylists() }
        runCatching { store.api.playlistsHolding(ids) }.onSuccess { held = it; heldCache[ids] = it }
            .onFailure { if (held == null) held = emptyMap() }
    }

    fun stateOf(p: Playlist): ToggleableState {
        wanted[p.id]?.let { return if (it) ToggleableState.On else ToggleableState.Off }
        val n = held?.get(p.id) ?: 0
        return when {
            n == 0 -> ToggleableState.Off
            n >= tracks.size -> ToggleableState.On
            else -> ToggleableState.Indeterminate
        }
    }
    fun plan(): Pair<List<Playlist>, List<Playlist>> {
        val add = ArrayList<Playlist>(); val remove = ArrayList<Playlist>()
        for (p in lists) {
            val choice = wanted[p.id] ?: continue
            val n = held?.get(p.id) ?: 0
            if (choice && n < tracks.size) add += p
            if (!choice && n > 0) remove += p
        }
        return add to remove
    }
    val (adding, removing) = plan()
    val changes = adding.size + removing.size

    fun save() {
        saving = true
        store.launch {
            try {
                adding.forEach { store.api.addToPlaylist(it.id, ids) }
                removing.forEach { store.api.removeFromPlaylist(it.id, ids) }
                heldCache.remove(ids)
                store.refreshPlaylists()
                val what = if (tracks.size == 1) tracks.first().name else "${tracks.size} songs"
                store.playback.notes.tryEmit(when {
                    changes == 1 && adding.size == 1 -> "Added to “${adding.first().shownName}”"
                    changes == 1 -> "Taken off “${removing.first().shownName}”"
                    else -> "$what: " + listOfNotNull(
                        adding.size.takeIf { it > 0 }?.let { "on $it lists" },
                        removing.size.takeIf { it > 0 }?.let { "off $it lists" }).joinToString(", ")
                })
                onDone()
            } finally { saving = false }
        }
    }

    // The lists that can take songs, arranged as the library is: pinned, each folder, the rest.
    val editable = lists.filter { it.canEdit }
    val known = folders.map { it.id }.toSet()
    val pinned = editable.filter { it.pinned }
    val inFolders = folders.map { f -> f to shelfOrder(editable.filter { it.folderId == f.id && !it.pinned }, LibrarySort.HAND) }
        .filter { it.second.isNotEmpty() }
    val loose = shelfOrder(editable.filter { !it.pinned && (it.folderId == null || it.folderId !in known) }, LibrarySort.HAND)

    ModalBottomSheet(onDismissRequest = onDone, sheetState = rememberModalBottomSheetState(skipPartiallyExpanded = true),
        containerColor = MaterialTheme.colorScheme.surfaceContainerHigh) {
        Column(Modifier.navigationBarsPadding()) {
            Row(Modifier.fillMaxWidth().padding(start = 20.dp, end = 16.dp, bottom = 8.dp), verticalAlignment = Alignment.CenterVertically) {
                TrackArt(tracks.first(), 44.dp, corner = 8.dp)
                Spacer(Modifier.width(12.dp))
                Column(Modifier.weight(1f)) {
                    Text(if (tracks.size > 1) "${tracks.size} songs" else tracks.first().name,
                        style = MaterialTheme.typography.titleSmall, maxLines = 1, overflow = TextOverflow.Ellipsis)
                    Text(if (tracks.size > 1) "${tracks.first().name} and ${tracks.size - 1} more" else tracks.first().artistLine,
                        style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant,
                        maxLines = 1, overflow = TextOverflow.Ellipsis)
                }
                Button(enabled = !saving, onClick = { if (changes == 0) onDone() else save() }) {
                    if (saving) CircularProgressIndicator(Modifier.size(16.dp), strokeWidth = 2.dp)
                    else Text(if (changes == 0) "Done" else "Save $changes")
                }
            }
            HorizontalDivider(color = MaterialTheme.colorScheme.outlineVariant)
            LazyColumn(Modifier.heightIn(max = 560.dp)) {
                item {
                    Row(Modifier.fillMaxWidth().clickable { naming = true }.padding(horizontal = 20.dp, vertical = 12.dp),
                        verticalAlignment = Alignment.CenterVertically) {
                        Icon(Icons.Rounded.Add, null, tint = MaterialTheme.colorScheme.primary, modifier = Modifier.width(48.dp))
                        Spacer(Modifier.width(12.dp))
                        Text("New playlist…", color = MaterialTheme.colorScheme.primary)
                    }
                }
                if (pinned.isNotEmpty()) {
                    item { PickerHead("Pinned") }
                    items(pinned, key = { "pin${it.id}" }) { p -> Tick(p, stateOf(p), held == null) { wanted[p.id] = stateOf(p) != ToggleableState.On } }
                }
                for ((f, inside) in inFolders) {
                    val isOpen = open[f.id] == true
                    val ticked = inside.count { stateOf(it) != ToggleableState.Off }
                    item(key = "f${f.id}") {
                        val turn by animateFloatAsState(if (isOpen) 180f else 0f, label = "fold")
                        Row(Modifier.fillMaxWidth().clickable { open[f.id] = !isOpen }.padding(horizontal = 20.dp, vertical = 8.dp),
                            verticalAlignment = Alignment.CenterVertically) {
                            FolderFaces(inside, 48.dp)
                            Spacer(Modifier.width(12.dp))
                            Column(Modifier.weight(1f)) {
                                Text(f.name, style = MaterialTheme.typography.titleSmall, maxLines = 1, overflow = TextOverflow.Ellipsis)
                                Text("${inside.size} playlists" + if (ticked > 0) " · $ticked ticked" else "",
                                    style = MaterialTheme.typography.bodySmall,
                                    color = if (ticked > 0) MaterialTheme.colorScheme.primary else MaterialTheme.colorScheme.onSurfaceVariant)
                            }
                            Icon(Icons.Rounded.ExpandMore, if (isOpen) "Close folder" else "Open folder",
                                tint = MaterialTheme.colorScheme.onSurfaceVariant, modifier = Modifier.rotate(turn))
                        }
                    }
                    if (isOpen) items(inside, key = { "in${it.id}" }) { p ->
                        Tick(p, stateOf(p), held == null, indent = true) { wanted[p.id] = stateOf(p) != ToggleableState.On }
                    }
                }
                if (loose.isNotEmpty()) {
                    if (pinned.isNotEmpty() || inFolders.isNotEmpty()) item { PickerHead("Everything else") }
                    items(loose, key = { "l${it.id}" }) { p -> Tick(p, stateOf(p), held == null) { wanted[p.id] = stateOf(p) != ToggleableState.On } }
                }
            }
        }
    }
    if (naming) NameDialog("New playlist", "") { name ->
        naming = false
        if (!name.isNullOrBlank()) store.launch {
            val id = store.api.createPlaylist(name.trim())
            store.api.addToPlaylist(id, ids)
            store.refreshPlaylists()
            store.playback.notes.tryEmit("Added to “${name.trim()}”")
            onDone()
        }
    }
}

@Composable
private fun PickerHead(text: String) {
    Text(text.uppercase(), style = dance.duckduck.wetowl.ui.theme.Kicker, color = MaterialTheme.colorScheme.onSurfaceVariant,
        modifier = Modifier.padding(start = 20.dp, top = 14.dp, bottom = 4.dp))
}

/** One list: its box (all, none, or some of the songs), its face, its name. */
@Composable
private fun Tick(p: Playlist, state: ToggleableState, loading: Boolean, indent: Boolean = false, onTap: () -> Unit) {
    val store = LocalStore.current
    Row(Modifier.fillMaxWidth().clickable(enabled = !loading, onClick = onTap)
        .padding(start = if (indent) 44.dp else 8.dp, end = 20.dp, top = 2.dp, bottom = 2.dp),
        verticalAlignment = Alignment.CenterVertically) {
        if (loading) CircularProgressIndicator(Modifier.padding(14.dp).size(20.dp), strokeWidth = 2.dp)
        else TriStateCheckbox(state, onClick = onTap)
        if (p.isFavourites) Icon(Icons.Rounded.Favorite, null, tint = MaterialTheme.colorScheme.primary, modifier = Modifier.size(40.dp).padding(8.dp))
        else Artwork(store.api.coverUrl(p), 40.dp, corner = 8.dp)
        Spacer(Modifier.width(12.dp))
        Column(Modifier.weight(1f)) {
            Text(p.shownName, style = MaterialTheme.typography.bodyLarge, maxLines = 1, overflow = TextOverflow.Ellipsis)
            Text("${p.count} songs", style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant)
        }
    }
}
