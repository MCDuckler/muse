package dance.duckduck.wetowl.ui

import androidx.compose.foundation.combinedClickable
import androidx.compose.foundation.lazy.rememberLazyListState
import sh.calvin.reorderable.rememberReorderableLazyListState
import sh.calvin.reorderable.ReorderableItem
import androidx.compose.ui.draw.drawBehind
import androidx.compose.ui.graphics.Color
import androidx.compose.material.icons.rounded.ArrowDropDown
import androidx.compose.material.icons.rounded.Check
import dance.duckduck.wetowl.core.orderPlaylists
import android.net.Uri
import android.provider.OpenableColumns
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.PickVisualMediaRequest
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.material.icons.rounded.CloudSync
import androidx.compose.foundation.clickable
import androidx.compose.foundation.verticalScroll
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.RowScope
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.navigationBarsPadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.statusBarsPadding
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.LazyRow
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.lazy.itemsIndexed
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.rounded.ArrowBack
import androidx.compose.material.icons.automirrored.rounded.Sort
import androidx.compose.material.icons.rounded.Add
import androidx.compose.material.icons.rounded.AutoAwesome
import androidx.compose.material.icons.rounded.Lock
import androidx.compose.material.icons.automirrored.rounded.PlaylistAdd
import androidx.compose.material.icons.rounded.GroupAdd
import androidx.compose.material.icons.rounded.BarChart
import androidx.compose.material.icons.rounded.Bookmark
import androidx.compose.material.icons.rounded.BookmarkBorder
import androidx.compose.material.icons.rounded.CloudDownload
import androidx.compose.material.icons.rounded.CreateNewFolder
import androidx.compose.material.icons.rounded.Delete
import androidx.compose.material.icons.rounded.DriveFileMove
import androidx.compose.material.icons.rounded.Edit
import androidx.compose.material.icons.rounded.Favorite
import androidx.compose.material.icons.rounded.Folder
import androidx.compose.material.icons.rounded.HideImage
import androidx.compose.material.icons.rounded.History
import androidx.compose.material.icons.rounded.Image
import androidx.compose.material.icons.rounded.MoreVert
import androidx.compose.material.icons.rounded.PlaylistRemove
import androidx.compose.material.icons.rounded.PlayArrow
import androidx.compose.material.icons.rounded.Sync
import androidx.compose.material.icons.rounded.ContentCopy
import androidx.compose.material.icons.rounded.OfflinePin
import androidx.compose.material.icons.rounded.PhonelinkErase
import androidx.compose.material.icons.rounded.PushPin
import androidx.compose.material.icons.rounded.Radio
import androidx.compose.material.icons.rounded.ThumbDown
import androidx.compose.material.icons.rounded.UploadFile
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.FilterChip
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.ModalBottomSheet
import androidx.compose.material3.RadioButton
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import dance.duckduck.wetowl.core.ApiError
import dance.duckduck.wetowl.core.Folder
import dance.duckduck.wetowl.core.Playlist
import dance.duckduck.wetowl.core.SmartList
import dance.duckduck.wetowl.core.Stats
import dance.duckduck.wetowl.core.Track
import dance.duckduck.wetowl.core.clearHistory
import dance.duckduck.wetowl.core.clearPlaylistCover
import dance.duckduck.wetowl.core.createFolder
import dance.duckduck.wetowl.core.deleteFolder
import dance.duckduck.wetowl.core.deletePlaylist
import dance.duckduck.wetowl.core.fetchPlaylist
import dance.duckduck.wetowl.core.folderTracks
import dance.duckduck.wetowl.core.fullHistory
import dance.duckduck.wetowl.core.movePlaylistItem
import dance.duckduck.wetowl.core.pinPlaylist
import dance.duckduck.wetowl.core.placePlaylist
import dance.duckduck.wetowl.core.removeFromPlaylist
import dance.duckduck.wetowl.core.renameFolder
import dance.duckduck.wetowl.core.renamePlaylist
import dance.duckduck.wetowl.core.savePlaylist
import dance.duckduck.wetowl.core.setPlaylistCover
import dance.duckduck.wetowl.core.smartList
import dance.duckduck.wetowl.core.smartLists
import dance.duckduck.wetowl.core.sortPlaylist
import dance.duckduck.wetowl.core.stats
import dance.duckduck.wetowl.core.suggestedFor
import dance.duckduck.wetowl.core.unsavePlaylist
import dance.duckduck.wetowl.core.upload
import dance.duckduck.wetowl.core.offlineSize
import dance.duckduck.wetowl.core.setPlaylistOpenEdit
import dance.duckduck.wetowl.core.similar
import dance.duckduck.wetowl.core.clonePlaylist
import dance.duckduck.wetowl.core.pullPlaylist
import dance.duckduck.wetowl.core.tuneStation
import dance.duckduck.wetowl.core.refreshStation
import dance.duckduck.wetowl.ui.theme.Kicker
import dance.duckduck.wetowl.ui.theme.RoundButton
import dance.duckduck.wetowl.ui.theme.tonal
import kotlinx.coroutines.sync.withLock
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext

// ----------------------------------------------------------------------- page chrome

/** Back, and whatever the page can do, floating over its top. */
@Composable
fun FloatingTop(modifier: Modifier = Modifier, actions: @Composable RowScope.() -> Unit = {}) {
    val go = LocalGo.current
    Row(modifier.fillMaxWidth().statusBarsPadding().padding(horizontal = 10.dp, vertical = 6.dp),
        verticalAlignment = Alignment.CenterVertically) {
        RoundButton(Icons.AutoMirrored.Rounded.ArrowBack, "Back", go::back, size = 42.dp)
        Spacer(Modifier.weight(1f))
        actions()
    }
}

/** A plain page: back, a title, actions, then the content. */
@Composable
fun PageBar(title: String, subtitle: String? = null, actions: @Composable RowScope.() -> Unit = {}) {
    val go = LocalGo.current
    Row(Modifier.fillMaxWidth().statusBarsPadding().padding(start = 4.dp, end = 8.dp, top = 6.dp, bottom = 4.dp),
        verticalAlignment = Alignment.CenterVertically) {
        IconButton(onClick = go::back) { Icon(Icons.AutoMirrored.Rounded.ArrowBack, "Back") }
        Column(Modifier.weight(1f).padding(start = 4.dp)) {
            Text(title, style = MaterialTheme.typography.titleLarge, maxLines = 1, overflow = TextOverflow.Ellipsis)
            subtitle?.let {
                Text(it, style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant)
            }
        }
        actions()
    }
}

private fun notes(store: dance.duckduck.wetowl.Store, s: String) { store.playback.notes.tryEmit(s) }

// ----------------------------------------------------------------------- playlists tab

/** Shortcuts at the top of the library: where your listening is kept. */
@Composable
private fun LibraryShortcuts() {
    val go = LocalGo.current
    Row(Modifier.fillMaxWidth().horizontalScroll(rememberScrollState()).padding(horizontal = 18.dp),
        horizontalArrangement = Arrangement.spacedBy(10.dp)) {
        Shortcut(Icons.Rounded.History, "History") { go.open("history") }
        Shortcut(Icons.Rounded.BarChart, "Your charts") { go.open("stats") }
        Shortcut(Icons.Rounded.OfflinePin, "On this phone") { go.open("offline") }
        Shortcut(Icons.Rounded.CloudDownload, "Downloads") { go.open("downloads") }
        Shortcut(Icons.Rounded.ThumbDown, "Not for me") { go.open("notforme") }
    }
}

@Composable
private fun Shortcut(icon: ImageVector, label: String, onClick: () -> Unit) {
    Row(Modifier.tonal(corner = 16.dp).clickable(onClick = onClick).padding(horizontal = 14.dp, vertical = 10.dp),
        verticalAlignment = Alignment.CenterVertically) {
        Icon(icon, null, tint = MaterialTheme.colorScheme.primary, modifier = Modifier.size(18.dp))
        Spacer(Modifier.width(8.dp))
        Text(label, style = MaterialTheme.typography.labelLarge)
    }
}

/** Folders, pins, smart lists and every playlist; making new ones; a file from the phone. */
@Composable
fun PlaylistsTab(bottom: PaddingValues) {
    val store = LocalStore.current
    val go = LocalGo.current
    val context = LocalContext.current
    val lists by store.playlists.collectAsState()
    val folders by store.folders.collectAsState()
    var smart by remember { mutableStateOf<List<SmartList>>(emptyList()) }
    var naming by remember { mutableStateOf<String?>(null) }
    var uploading by remember { mutableStateOf(false) }
    LaunchedEffect(Unit) {
        store.refreshPlaylists()
        runCatching { smart = store.api.smartLists() }
    }
    val upload = rememberLauncherForActivityResult(ActivityResultContracts.OpenMultipleDocuments()) { uris: List<Uri> ->
        if (uris.isEmpty()) return@rememberLauncherForActivityResult
        uploading = true
        store.launch {
            try {
                for (uri in uris) {
                    val name = context.contentResolver.query(uri, arrayOf(OpenableColumns.DISPLAY_NAME), null, null, null)
                        ?.use { c -> if (c.moveToFirst()) c.getString(0) else null } ?: "upload"
                    val bytes = withContext(Dispatchers.IO) {
                        context.contentResolver.openInputStream(uri)?.use { it.readBytes() }
                    } ?: continue
                    val t = store.api.upload(bytes, name)
                    notes(store, "Added ${t.name}")
                }
            } finally { uploading = false }
        }
    }

    // How the shelves are laid out, and which folders are open: both remembered.
    var sort by remember { mutableStateOf(LibrarySort.of(store.prefs.string("librarySort"))) }
    var open by remember {
        mutableStateOf(store.prefs.string("openFolders")?.split(',')?.mapNotNull { it.toIntOrNull() }?.toSet() ?: emptySet())
    }
    fun setOpen(id: Int, on: Boolean) {
        open = if (on) open + id else open - id
        store.prefs.setString("openFolders", open.joinToString(","))
    }
    val known = folders.map { it.id }.toSet()
    // One shelf per folder, and the box for everything loose.
    val shelves = remember(lists, folders, sort) {
        lists.groupBy { it.folderId?.takeIf { f -> f in known } }.mapValues { shelfOrder(it.value, sort) }
    }

    // A playlist being carried: its shelf in the order it is being dragged into, and the
    // folder it is held over, if any. Shown in place of the house's order until let go.
    var heldId by remember { mutableStateOf<Int?>(null) }
    var heldFolder by remember { mutableStateOf<Int?>(null) }
    var held by remember { mutableStateOf<List<Playlist>>(emptyList()) }
    var over by remember { mutableStateOf<Int?>(null) }
    fun shelf(folderId: Int?): List<Playlist> =
        if (heldId != null && heldFolder == folderId) held else shelves[folderId].orEmpty()
    val haptics = androidx.compose.ui.platform.LocalHapticFeedback.current
    val listState = rememberLazyListState()
    val reorder = rememberReorderableLazyListState(listState) { from, to ->
        val tk = to.key as? String ?: return@rememberReorderableLazyListState
        val fk = from.key as? String ?: return@rememberReorderableLazyListState
        if (tk.startsWith("f")) {
            val f = tk.drop(1).toIntOrNull()
            if (f != over && f != heldFolder) haptics.performHapticFeedback(androidx.compose.ui.hapticfeedback.HapticFeedbackType.SegmentTick)
            over = f?.takeIf { it != heldFolder }
            return@rememberReorderableLazyListState
        }
        over = null
        // Moved along its own shelf, in your own order only: any other order is not one you set.
        if (sort != LibrarySort.HAND) return@rememberReorderableLazyListState
        val a = held.indexOfFirst { "p${it.id}" == fk }
        val b = held.indexOfFirst { "p${it.id}" == tk }
        if (a < 0 || b < 0 || held[b].isFavourites) return@rememberReorderableLazyListState
        held = held.toMutableList().apply { add(b, removeAt(a)) }
    }
    fun pickUp(p: Playlist) {
        haptics.performHapticFeedback(androidx.compose.ui.hapticfeedback.HapticFeedbackType.LongPress)
        val f = p.folderId?.takeIf { it in known }
        heldFolder = f; held = shelves[f].orEmpty(); heldId = p.id; over = null
    }
    fun letGo() {
        val id = heldId ?: return
        val into = over
        val from = heldFolder
        val order = held
        over = null
        fun done() { heldId = null; held = emptyList() }
        when {
            into != null -> store.launch {
                try {
                    store.api.placePlaylist(id, into)
                    store.refreshPlaylists()
                    setOpen(into, true)
                    notes(store, "“${lists.firstOrNull { it.id == id }?.name}” is in “${folders.firstOrNull { it.id == into }?.name}”")
                } finally { done() }
            }
            order.map { it.id } != shelves[from].orEmpty().map { it.id } -> store.launch {
                try { store.api.orderPlaylists(order.map { it.id }, from); store.refreshPlaylists() } finally { done() }
            }
            else -> done()
        }
    }

    /** A playlist on a shelf: held to move it — along the shelf, or onto a folder. */
    fun androidx.compose.foundation.lazy.LazyListScope.shelfRows(lists: List<Playlist>, indent: Boolean) {
        items(lists, key = { "p${it.id}" }) { p ->
            ReorderableItem(reorder, key = "p${p.id}") { dragging ->
                PlaylistRow(p, indent = indent, lifted = dragging,
                    modifier = if (p.isFavourites) Modifier else Modifier.longPressDraggableHandle(
                        onDragStarted = { pickUp(p) }, onDragStopped = { letGo() }))
            }
        }
    }

    LazyColumn(state = listState, contentPadding = bottom) {
        item { LibraryShortcuts() }
        if (smart.isNotEmpty()) {
            item { SectionLabel("Made from your library") }
            item {
                LazyRow(contentPadding = PaddingValues(horizontal = 18.dp), horizontalArrangement = Arrangement.spacedBy(10.dp)) {
                    items(smart, key = { it.id }) { s ->
                        Column(Modifier.width(140.dp).tonal(corner = 18.dp).clickable { go.open("smart/${Uri.encode(s.id)}") }
                            .padding(14.dp)) {
                            Icon(Icons.Rounded.AutoAwesome, null, tint = MaterialTheme.colorScheme.primary, modifier = Modifier.size(20.dp))
                            Spacer(Modifier.height(10.dp))
                            Text(s.name, style = MaterialTheme.typography.titleSmall, maxLines = 1, overflow = TextOverflow.Ellipsis)
                            Text("${s.count} songs", style = MaterialTheme.typography.bodySmall,
                                color = MaterialTheme.colorScheme.onSurfaceVariant)
                        }
                    }
                }
            }
        }
        item {
            SectionLabel("Playlists") {
                // How they are laid out: set once and left, so a quiet menu rather than chips.
                var sorting by remember { mutableStateOf(false) }
                Box {
                    androidx.compose.material3.TextButton(onClick = { sorting = true }) {
                        Text(sort.label, style = MaterialTheme.typography.labelLarge)
                        Icon(Icons.Rounded.ArrowDropDown, null, Modifier.size(18.dp))
                    }
                    androidx.compose.material3.DropdownMenu(sorting, onDismissRequest = { sorting = false }) {
                        LibrarySort.entries.forEach { s ->
                            androidx.compose.material3.DropdownMenuItem(
                                text = {
                                    Column {
                                        Text(s.label)
                                        if (s == LibrarySort.HAND) Text("Hold a playlist to move it",
                                            style = MaterialTheme.typography.bodySmall,
                                            color = MaterialTheme.colorScheme.onSurfaceVariant)
                                    }
                                },
                                trailingIcon = { if (s == sort) Icon(Icons.Rounded.Check, null) },
                                onClick = { sort = s; store.prefs.setString("librarySort", s.id); sorting = false })
                        }
                    }
                }
                // One way to make something new, rather than a row of icons to tell apart.
                var adding by remember { mutableStateOf(false) }
                Box {
                    IconButton(onClick = { adding = true }) { Icon(Icons.Rounded.Add, "New…") }
                    androidx.compose.material3.DropdownMenu(adding, onDismissRequest = { adding = false }) {
                        androidx.compose.material3.DropdownMenuItem(text = { Text("New playlist") },
                            leadingIcon = { Icon(Icons.AutoMirrored.Rounded.PlaylistAdd, null) },
                            onClick = { adding = false; naming = "playlist" })
                        androidx.compose.material3.DropdownMenuItem(text = { Text("New folder") },
                            leadingIcon = { Icon(Icons.Rounded.CreateNewFolder, null) },
                            onClick = { adding = false; naming = "folder" })
                        androidx.compose.material3.DropdownMenuItem(text = { Text("Add a song from this phone") },
                            leadingIcon = { Icon(Icons.Rounded.UploadFile, null) }, enabled = !uploading,
                            onClick = { adding = false; upload.launch(arrayOf("audio/*")) })
                    }
                }
            }
        }
        if (uploading) item { Text("Sending to the house…", style = MaterialTheme.typography.bodySmall,
            color = MaterialTheme.colorScheme.primary, modifier = Modifier.padding(horizontal = 20.dp)) }
        if (lists.isEmpty()) item { Loading() }
        // The folders, each opening in place, then everything loose.
        for (f in folders) {
            val inside = shelf(f.id)
            val isOpen = f.id in open
            item(key = "f${f.id}") {
                // A place a carried playlist can be dropped, though never carried itself.
                ReorderableItem(reorder, key = "f${f.id}") {
                    FolderCard(f, inside, isOpen, lit = over == f.id, onToggle = { setOpen(f.id, !isOpen) })
                }
            }
            if (isOpen) shelfRows(inside, indent = true)
        }
        shelfRows(shelf(null), indent = false)
    }
    when (naming) {
        "folder" -> NameDialog("New folder", "") { n ->
            naming = null
            if (!n.isNullOrBlank()) store.launch { store.api.createFolder(n.trim()); store.refreshPlaylists() }
        }
        "playlist" -> NameDialog("New playlist", "") { n ->
            naming = null
            if (!n.isNullOrBlank()) store.launch {
                val id = store.api.createPlaylist(n.trim()); store.refreshPlaylists(); go.playlist(id)
            }
        }
    }
}

@Composable
private fun ListRow(art: @Composable () -> Unit, title: String, sub: String, onClick: () -> Unit,
                    trailing: (@Composable () -> Unit)? = null, modifier: Modifier = Modifier,
                    indent: Boolean = false, lifted: Boolean = false, tag: String? = null) {
    val rule = MaterialTheme.colorScheme.outlineVariant
    Row(modifier.fillMaxWidth()
        .background(if (lifted) MaterialTheme.colorScheme.surfaceContainerHighest else Color.Transparent,
            RoundedCornerShape(18.dp))
        // In a folder: stood behind a rule, under the folder's card.
        .then(if (indent) Modifier.drawBehind {
            drawLine(rule, androidx.compose.ui.geometry.Offset(37.dp.toPx(), 0f),
                androidx.compose.ui.geometry.Offset(37.dp.toPx(), size.height), strokeWidth = 2.dp.toPx())
        } else Modifier)
        .clickable(onClick = onClick)
        .padding(start = if (indent) 54.dp else 18.dp, end = 18.dp, top = 8.dp, bottom = 8.dp),
        verticalAlignment = Alignment.CenterVertically) {
        art()
        Spacer(Modifier.width(14.dp))
        Column(Modifier.weight(1f)) {
            Row(verticalAlignment = Alignment.CenterVertically) {
                Text(title, style = MaterialTheme.typography.titleSmall, maxLines = 1, overflow = TextOverflow.Ellipsis,
                    modifier = Modifier.weight(1f, fill = false))
                if (tag != null) { Spacer(Modifier.width(8.dp)); SourceTag(tag) }
            }
            Text(sub, style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant,
                maxLines = 1, overflow = TextOverflow.Ellipsis)
        }
        trailing?.invoke()
    }
}

/** Where a mirrored list comes from: the service's name in a small outlined pill. */
@Composable
fun SourceTag(name: String) {
    val c = MaterialTheme.colorScheme.primary
    Text(name, style = MaterialTheme.typography.labelSmall.copy(fontWeight = androidx.compose.ui.text.font.FontWeight.Bold),
        color = c, maxLines = 1,
        modifier = Modifier.border(1.dp, c.copy(alpha = 0.6f), RoundedCornerShape(50))
            .padding(horizontal = 7.dp, vertical = 1.dp))
}

/** On a mirrored list's page: that it follows a list elsewhere, so changes are made there. */
@Composable
private fun MirrorNote(p: Playlist, onSynced: () -> Unit = {}) {
    val store = LocalStore.current
    Row(Modifier.fillMaxWidth().padding(start = 24.dp, end = 12.dp, top = 4.dp, bottom = 4.dp), verticalAlignment = Alignment.CenterVertically) {
        Icon(Icons.Rounded.CloudSync, null, tint = MaterialTheme.colorScheme.primary, modifier = Modifier.size(16.dp))
        Spacer(Modifier.width(8.dp))
        Text("Mirrored from ${p.mirrorOf} · sync to take in what changed there",
            style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant,
            modifier = Modifier.weight(1f))
        // A copy of somebody else's list follows the original; this reads it again from there.
        if (p.ownerName == null) TextButton(onClick = {
            store.launch {
                store.api.pullPlaylist(p.id)
                notes(store, "Syncing ${p.shownName} — the changes arrive in a moment")
                kotlinx.coroutines.delay(5000)
                onSynced()
            }
        }) { Text("Sync now") }
    }
}

@Composable
fun PlaylistRow(p: Playlist, modifier: Modifier = Modifier, indent: Boolean = false, lifted: Boolean = false) {
    val store = LocalStore.current
    val go = LocalGo.current
    var menu by remember { mutableStateOf(false) }
    ListRow(
        modifier = modifier, indent = indent, lifted = lifted,
        art = {
            if (p.isFavourites) {
                Box(Modifier.size(56.dp).tonal(corner = 14.dp, color = MaterialTheme.colorScheme.primaryContainer),
                    contentAlignment = Alignment.Center) {
                    Icon(Icons.Rounded.Favorite, null, tint = MaterialTheme.colorScheme.primary)
                }
            } else Artwork(store.api.coverUrl(p), 56.dp, corner = 14.dp)
        },
        title = p.shownName,
        tag = p.mirrorOf,
        sub = listOfNotNull("${p.count} songs", p.ownerName?.takeIf { it != p.mirrorOf }?.let { "by $it" },
            if (p.stationId != null) "station" else null).joinToString(" · "),
        onClick = { go.playlist(p.id) },
        trailing = {
            if (p.pinned) Icon(Icons.Rounded.PushPin, "Pinned", tint = MaterialTheme.colorScheme.onSurfaceVariant,
                modifier = Modifier.size(16.dp))
            if (!p.isFavourites) IconButton(onClick = { menu = true }) {
                Icon(Icons.Rounded.MoreVert, "More", tint = MaterialTheme.colorScheme.onSurfaceVariant)
            }
        },
    )
    if (menu) PlaylistSheet(p, onDismiss = { menu = false }, onChanged = {}, onDeleted = {})
}

// ----------------------------------------------------------------------- one playlist

private val SORTS = listOf(
    "added_desc" to "Recently added",
    "added_asc" to "First added",
    "manual" to "Your order (drag to move)",
    "title" to "Title",
    "artist" to "Artist",
    "album" to "Record",
    "year" to "Newest records",
    "duration" to "Shortest first",
)

/** What can be done to a whole list. */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun PlaylistSheet(p: Playlist, onDismiss: () -> Unit, onChanged: (Playlist?) -> Unit, onDeleted: () -> Unit) {
    val store = LocalStore.current
    val context = LocalContext.current
    val folders by store.folders.collectAsState()
    var dialog by remember { mutableStateOf<String?>(null) }
    val mine = p.ownerName == null
    val pickCover = rememberLauncherForActivityResult(ActivityResultContracts.PickVisualMedia()) { uri: Uri? ->
        if (uri != null) store.launch {
            val bytes = withContext(Dispatchers.IO) { context.contentResolver.openInputStream(uri)?.use { it.readBytes() } }
                ?: throw ApiError(-1, "Could not read that picture")
            store.api.setPlaylistCover(p.id, bytes)
            store.refreshPlaylists(); onChanged(null)
        }
        onDismiss()
    }
    ModalBottomSheet(onDismissRequest = onDismiss, containerColor = MaterialTheme.colorScheme.surfaceContainerHigh) {
        Column(Modifier.verticalScroll(androidx.compose.foundation.rememberScrollState()).navigationBarsPadding().padding(bottom = 8.dp)) {
            Text(p.shownName, style = MaterialTheme.typography.titleMedium, maxLines = 1, overflow = TextOverflow.Ellipsis,
                modifier = Modifier.padding(horizontal = 24.dp, vertical = 8.dp))
            HorizontalDivider(Modifier.padding(vertical = 6.dp), color = MaterialTheme.colorScheme.outlineVariant)
            if (p.canEdit && !p.isFavourites) SheetItem(Icons.Rounded.Edit, "Rename…") { dialog = "rename" }
            if (p.canEdit) SheetItem(Icons.AutoMirrored.Rounded.Sort, "Sort…") { dialog = "sort" }
            SheetItem(Icons.Rounded.PushPin, if (p.pinned) "Unpin" else "Pin to the top") {
                store.launch { store.api.pinPlaylist(p.id, !p.pinned); store.refreshPlaylists() }; onDismiss()
            }
            if (!p.isFavourites) SheetItem(Icons.Rounded.DriveFileMove, "Move to folder…") { dialog = "folder" }
            if (p.canEdit && !p.isFavourites) {
                SheetItem(Icons.Rounded.Image, "Choose a cover…") {
                    pickCover.launch(PickVisualMediaRequest(ActivityResultContracts.PickVisualMedia.ImageOnly))
                }
                if (p.coverUrl != null) SheetItem(Icons.Rounded.HideImage, "Use the songs' covers") {
                    store.launch { store.api.clearPlaylistCover(p.id); store.refreshPlaylists(); onChanged(null) }; onDismiss()
                }
            }
            val keyOf = "playlist:${p.id}"
            val keptHere = store.offline.kept.collectAsState().value.any { it.key == keyOf }
            SheetItem(if (keptHere) Icons.Rounded.PhonelinkErase else Icons.Rounded.OfflinePin,
                if (keptHere) "Take off this phone" else "Keep on this phone") {
                if (keptHere) store.offline.forget(keyOf)
                else store.launch {
                    val full = p.tracks ?: store.api.playlist(p.id).tracks.orEmpty()
                    store.offline.keep(keyOf, p.shownName, full)
                    val mb = runCatching { store.api.offlineSize(playlistId = p.id).second }.getOrNull()
                    notes(store, "Keeping ${full.size} songs on this phone" +
                        (mb?.takeIf { it >= 1 }?.let { " · about ${it.toInt()} MB" } ?: ""))
                }
                onDismiss()
            }
            SheetItem(Icons.Rounded.CloudDownload, "Fetch the audio of every song") {
                store.launch { val n = store.api.fetchPlaylist(p.id); notes(store, if (n == 0) "All here already" else "Fetching $n songs") }
                onDismiss()
            }
            if (!mine) SheetItem(if (p.saved) Icons.Rounded.Bookmark else Icons.Rounded.BookmarkBorder,
                if (p.saved) "Remove from your library" else "Save to your library") {
                store.launch {
                    if (p.saved) store.api.unsavePlaylist(p.id) else store.api.savePlaylist(p.id)
                    store.refreshPlaylists(); onChanged(null)
                }
                onDismiss()
            }
            if (p.kind != "local" && p.kind != "favourites" && p.kind != "station" && mine) {
                SheetItem(Icons.Rounded.Sync, "Sync with ${PLACE_NAMES[p.kind] ?: p.kind.replaceFirstChar { it.uppercase() }} now") {
                    store.launch { store.api.pullPlaylist(p.id); notes(store, "Syncing ${p.shownName}"); onChanged(null) }
                    onDismiss()
                }
                SheetItem(Icons.Rounded.ContentCopy, "Make my own copy") {
                    store.launch {
                        val id = store.api.clonePlaylist(p.id)
                        store.refreshPlaylists(); notes(store, "Copied — the copy is yours to change")
                        id?.let { onChanged(null) }
                    }
                    onDismiss()
                }
            }
            if (mine && p.kind == "local") SheetItem(if (p.openEdit) Icons.Rounded.Lock else Icons.Rounded.GroupAdd,
                if (p.openEdit) "Only I can add songs" else "Let everyone here add songs") {
                store.launch {
                    val on = store.api.setPlaylistOpenEdit(p.id, !p.openEdit)
                    store.refreshPlaylists(); onChanged(null)
                    notes(store, if (on) "Anybody here can add to \"${p.name}\" now" else "Only you can change \"${p.name}\" now")
                }
                onDismiss()
            }
            if (mine && !p.isFavourites) SheetItem(Icons.Rounded.Delete, "Delete playlist…") { dialog = "delete" }
        }
    }
    when (dialog) {
        "rename" -> NameDialog("Rename", p.name) { n ->
            dialog = null
            if (!n.isNullOrBlank()) store.launch { onChanged(store.api.renamePlaylist(p.id, n.trim())); store.refreshPlaylists() }
            onDismiss()
        }
        "sort" -> ChoiceDialog("Sort", SORTS, p.sort ?: "added_desc") { s ->
            dialog = null
            if (s != null) store.launch { onChanged(store.api.sortPlaylist(p.id, s)) }
            onDismiss()
        }
        "folder" -> ChoiceDialog("Move to folder",
            listOf("" to "No folder") + folders.map { "${it.id}" to it.name }, p.folderId?.toString() ?: "") { s ->
            dialog = null
            if (s != null) store.launch { store.api.placePlaylist(p.id, s.toIntOrNull()); store.refreshPlaylists() }
            onDismiss()
        }
        "delete" -> Confirm("Delete \"${p.name}\"?", "The list goes; the songs stay in your library.", "Delete") { yes ->
            dialog = null
            if (yes) store.launch { store.api.deletePlaylist(p.id); store.refreshPlaylists(); onDeleted() }
            onDismiss()
        }
    }
}

@Composable
fun ChoiceDialog(title: String, options: List<Pair<String, String>>, current: String, onDone: (String?) -> Unit) {
    AlertDialog(
        onDismissRequest = { onDone(null) },
        title = { Text(title) },
        text = {
            LazyColumn(Modifier.heightIn(max = 440.dp)) {
                items(options, key = { it.first }) { (k, label) ->
                    Row(Modifier.fillMaxWidth().clip(RoundedCornerShape(12.dp)).clickable { onDone(k) }.padding(vertical = 2.dp),
                        verticalAlignment = Alignment.CenterVertically) {
                        RadioButton(selected = k == current, onClick = { onDone(k) })
                        Text(label)
                    }
                }
            }
        },
        confirmButton = { TextButton(onClick = { onDone(null) }) { Text("Cancel") } },
    )
}

/** One playlist: play, shuffle, its songs to drag about and take off, and what might fit. */
@Composable
fun PlaylistScreen(id: Int, bottom: PaddingValues) {
    val store = LocalStore.current
    val go = LocalGo.current
    val now by store.playback.now.collectAsState()
    var p by remember { mutableStateOf<Playlist?>(null) }
    var error by remember { mutableStateOf<String?>(null) }
    var attempt by remember { mutableIntStateOf(0) }
    var menu by remember { mutableStateOf(false) }
    var suggested by remember { mutableStateOf<List<Track>>(emptyList()) }
    // Moves sent one after another, in the order they were made.
    val movingLock = remember { kotlinx.coroutines.sync.Mutex() }
    var moving by remember { mutableIntStateOf(0) }
    LaunchedEffect(id, attempt) {
        try { p = store.api.playlist(id); error = null } catch (e: ApiError) { error = e.message }
    }
    // Songs arriving in the house show on the list as they arrive: a song fetched turns
    // ready, one that failed says so. A copy of somebody else's list is still filling up
    // while its songs come in, so it hears every song's news, not only its own. At most a
    // reload every few seconds, however many arrive at once.
    var reloadDue by remember { mutableStateOf(false) }
    HouseNews(id, watching = { p?.tracks?.map { it.id }?.toSet() ?: emptySet() }, any = p?.isMirror == true) {
        if (reloadDue) return@HouseNews
        reloadDue = true
        store.launch {
            try { kotlinx.coroutines.delay(3000); runCatching { p = store.api.playlist(id) } } finally { reloadDue = false }
        }
    }
    LaunchedEffect(id, p?.canEdit) {
        if (p?.canEdit == true && p?.isFavourites == false) runCatching { suggested = store.api.suggestedFor(id) }
    }
    val list = p
    Box(Modifier.fillMaxSize()) {
        if (list == null) {
            Box(Modifier.statusBarsPadding().padding(top = 56.dp)) {
                if (error != null) ErrorRetry(error!!, { attempt++ }) else Loading()
            }
        } else {
            val tracks = list.tracks.orEmpty()
            val editable = list.canEdit
            val overlay = bottom.calculateBottomPadding()
            QueueList(
                rows = tracks,
                litRow = tracks.indexOfFirst { it.id == now.track?.id },
                overlay = overlay,
                onTap = { i -> store.play(tracks, i, list.shownName) },
                onMove = if (editable && list.sort == "manual") move@{ from, to ->
                    // On screen at once, from the list as it is now (not as it was drawn).
                    val cur = p ?: return@move
                    val rows = cur.tracks.orEmpty()
                    if (from !in rows.indices || to !in rows.indices) return@move
                    p = cur.copy(tracks = rows.toMutableList().apply { add(to, removeAt(from)) })
                    val mine = ++moving
                    store.launch {
                        val failed = runCatching { movingLock.withLock { store.api.movePlaylistItem(list.id, from, to) } }.exceptionOrNull()
                        // The house's order read back only if nothing has moved since. A long list
                        // takes a while to read: taken after a later move, it put that move back
                        // on screen, the next drag was counted against the wrong order, and the
                        // house moved the songs beside the one carried.
                        if (moving != mine) return@launch
                        val fresh = runCatching { store.api.playlist(list.id) }.getOrNull()
                        if (fresh != null && moving == mine) {
                            val now = p
                            // The same order: the rows on screen kept as they are, so a song on
                            // the list twice keeps its name and nothing is drawn again.
                            p = if (now != null && now.tracks.orEmpty().map { it.id } == fresh.tracks.orEmpty().map { it.id }) now else fresh
                        }
                        failed?.let { throw it }
                    }
                } else null,
                // No swipe to take a song off: too easy to do by accident on a list somebody made
                // by hand. It is in the song's menu.
                onRemove = null,
                extraActions = if (editable) { t -> listOf(SheetAction(Icons.Rounded.PlaylistRemove, "Take off this list") {
                    p = list.copy(tracks = tracks.filter { it.id != t.id })
                    store.launch { p = store.api.removeFromPlaylist(list.id, listOf(t.id)); store.refreshPlaylists() }
                }) } else null,
                header = {
                    item {
                        CollectionHead(store.api.coverUrl(list), list.shownName,
                            listOfNotNull("${tracks.size} songs", list.ownerName?.takeIf { it != list.mirrorOf }?.let { "by $it" },
                                SORTS.firstOrNull { it.first == list.sort }?.second?.takeIf { list.sort != "added_desc" })
                                .joinToString(" · "),
                            onPlay = { store.play(tracks, 0, list.shownName) },
                            onShuffle = { store.play(tracks.shuffled(), 0, list.shownName) },
                            playEnabled = tracks.isNotEmpty(),
                            extra = if (list.stationId != null) {{
                                RoundButton(Icons.Rounded.Radio, "More like this", {
                                    store.launch {
                                        val q = store.playback.now.value.queue
                                        if (q != null) store.api.extendStation(list.stationId, q.id)
                                        p = store.api.playlist(list.id)
                                    }
                                }, size = 52.dp)
                            }} else null)
                    }
                    if (list.isMirror) item { MirrorNote(list, onSynced = { attempt++ }) }
                    if (list.stationId != null) item {
                        var fresh by remember(list.stationFresh) { mutableStateOf(list.stationFresh ?: 0.5f) }
                        Column(Modifier.padding(horizontal = 24.dp)) {
                            Row(verticalAlignment = Alignment.CenterVertically) {
                                Text("Familiar", style = MaterialTheme.typography.labelMedium, color = MaterialTheme.colorScheme.onSurfaceVariant)
                                androidx.compose.material3.Slider(value = fresh, onValueChange = { fresh = it },
                                    onValueChangeFinished = { store.launch { p = store.api.tuneStation(list.stationId, fresh) } },
                                    modifier = Modifier.weight(1f).padding(horizontal = 10.dp))
                                Text("New", style = MaterialTheme.typography.labelMedium, color = MaterialTheme.colorScheme.onSurfaceVariant)
                            }
                            androidx.compose.material3.TextButton(onClick = {
                                store.launch { p = store.api.refreshStation(list.stationId); notes(store, "Station written again") }
                            }) { Text("Write it again") }
                        }
                    }
                    if (list.unmatched > 0) item {
                        androidx.compose.material3.TextButton(onClick = { go.open("unmatched/${list.id}") },
                            modifier = Modifier.padding(horizontal = 16.dp)) {
                            Text("${list.unmatched} songs were not found — fix them")
                        }
                    }
                    if (tracks.isEmpty()) item { Empty("No songs on this list yet. Add some from any song's menu.") }
                },
                footer = {
                    if (suggested.isNotEmpty()) {
                        item { SectionLabel("Might fit") }
                        items(suggested.take(12), key = { "s" + it.id }) { t ->
                            SongRow(t, onClick = { store.play(listOf(t), 0, list.shownName) },
                                trailing = {
                                    IconButton(onClick = {
                                        suggested = suggested - t
                                        store.launch {
                                            store.api.addToPlaylist(list.id, listOf(t.id))
                                            p = store.api.playlist(list.id); store.refreshPlaylists()
                                        }
                                    }) { Icon(Icons.Rounded.Add, "Add to ${list.shownName}", tint = MaterialTheme.colorScheme.primary) }
                                })
                        }
                    }
                },
            )
        }
        FloatingTop {
            if (list != null && !list.isFavourites || list?.canEdit == true) {
                RoundButton(Icons.Rounded.MoreVert, "Playlist options", { menu = true }, size = 42.dp)
            }
        }
    }
    if (menu && list != null) PlaylistSheet(list, onDismiss = { menu = false },
        onChanged = { changed -> if (changed != null) p = changed else attempt++ },
        onDeleted = { go.back() })
}

// ----------------------------------------------------------------------- folder

@Composable
fun FolderScreen(id: Int, bottom: PaddingValues) {
    val store = LocalStore.current
    val go = LocalGo.current
    val lists by store.playlists.collectAsState()
    val folders by store.folders.collectAsState()
    val folder = folders.firstOrNull { it.id == id }
    var dialog by remember { mutableStateOf<String?>(null) }
    val inside = lists.filter { it.folderId == id }
    Column(Modifier.fillMaxSize()) {
        PageBar(folder?.name ?: "Folder", "${inside.size} playlists") {
            IconButton(onClick = {
                store.launch {
                    val all = store.api.folderTracks(id)
                    if (all.isNotEmpty()) store.play(all, 0, folder?.name ?: "Folder")
                }
            }) { Icon(Icons.Rounded.PlayArrow, "Play everything", tint = MaterialTheme.colorScheme.primary) }
            IconButton(onClick = { dialog = "rename" }) { Icon(Icons.Rounded.Edit, "Rename folder") }
            IconButton(onClick = { dialog = "delete" }) { Icon(Icons.Rounded.Delete, "Delete folder") }
        }
        LazyColumn(contentPadding = bottom) {
            if (inside.isEmpty()) item { Empty("Nothing in here yet. Move a playlist in from its menu.") }
            items(inside, key = { it.id }) { PlaylistRow(it) }
        }
    }
    when (dialog) {
        "rename" -> NameDialog("Rename folder", folder?.name ?: "") { n ->
            dialog = null
            if (!n.isNullOrBlank()) store.launch { store.api.renameFolder(id, n.trim()); store.refreshPlaylists() }
        }
        "delete" -> Confirm("Delete this folder?", "The playlists in it stay, out of any folder.", "Delete") { yes ->
            dialog = null
            if (yes) store.launch { store.api.deleteFolder(id); store.refreshPlaylists(); go.back() }
        }
    }
}

// ----------------------------------------------------------------------- song lists

/** A plain page of songs read once: smart lists, history, what is not for you. */
@Composable
private fun SongsPage(
    title: String,
    bottom: PaddingValues,
    load: suspend () -> Pair<String?, List<Track>>,
    emptyText: String,
    key: Any = title,
    actions: @Composable RowScope.(List<Track>) -> Unit = {},
    rowActions: ((Track) -> List<SheetAction>)? = null,
) {
    val store = LocalStore.current
    val now by store.playback.now.collectAsState()
    var items by remember(key) { mutableStateOf<List<Track>?>(null) }
    var blurb by remember(key) { mutableStateOf<String?>(null) }
    var error by remember { mutableStateOf<String?>(null) }
    var attempt by remember { mutableIntStateOf(0) }
    LaunchedEffect(key, attempt) {
        try { val (b, l) = load(); blurb = b; items = l; error = null } catch (e: ApiError) { error = e.message }
    }
    Column(Modifier.fillMaxSize()) {
        PageBar(title, blurb ?: items?.let { "${it.size} songs" }) {
            items?.let { l ->
                if (l.isNotEmpty()) RoundButton(Icons.Rounded.PlayArrow, "Play",
                    { store.play(l, 0, title) }, size = 40.dp, accent = true)
                actions(l)
            }
        }
        val l = items
        when {
            error != null && l == null -> ErrorRetry(error!!, { attempt++ })
            l == null -> Loading()
            l.isEmpty() -> Empty(emptyText)
            else -> LazyColumn(contentPadding = bottom) {
                itemsIndexed(l, key = { i, t -> "$i-${t.id}" }) { i, t ->
                    SongRow(t, onClick = { store.play(l, i, title) }, lit = t.id == now.track?.id,
                        modifier = Modifier.padding(horizontal = 8.dp), extraActions = rowActions?.invoke(t).orEmpty())
                }
            }
        }
    }
}

@Composable
fun SmartListScreen(id: String, bottom: PaddingValues) {
    val store = LocalStore.current
    var name by remember { mutableStateOf("") }
    SongsPage(name.ifEmpty { "Made for you" }, bottom, {
        val (s, l) = store.api.smartList(id); name = s.name; s.blurb.ifBlank { null } to l
    }, "Nothing on this list right now.", key = id)
}

@Composable
fun HistoryScreen(bottom: PaddingValues) {
    val store = LocalStore.current
    var clearing by remember { mutableStateOf(false) }
    var generation by remember { mutableIntStateOf(0) }
    SongsPage("History", bottom, { null to store.api.fullHistory() }, "Nothing played yet.", key = generation,
        actions = { l -> if (l.isNotEmpty()) IconButton(onClick = { clearing = true }) { Icon(Icons.Rounded.Delete, "Clear history") } })
    if (clearing) Confirm("Clear your history?", "What you played is forgotten. Your charts and picks start again.", "Clear") { yes ->
        clearing = false
        if (yes) store.launch { store.api.clearHistory(); store.refreshHome(); generation++ }
    }
}

@Composable
fun NotForMeScreen(bottom: PaddingValues) {
    val store = LocalStore.current
    val ids by store.dislikes.collectAsState()
    SongsPage("Not for me", bottom, {
        "Never picked for you, never in a station" to ids.toList().takeLast(150).reversed()
            .mapNotNull { runCatching { store.api.track(it) }.getOrNull() }
    }, "Nothing here. Mark a song \"not for me\" from its menu and it is never picked for you again.",
        key = ids.size,
        rowActions = { t -> listOf(SheetAction(Icons.Rounded.ThumbDown, "Take it back") {
            store.launch { store.setDislike(t, false) }
        }) })
}

// ----------------------------------------------------------------------- charts

private val PERIODS = listOf("week" to "Week", "month" to "Month", "year" to "Year", "all" to "All time")

@Composable
fun StatsScreen(bottom: PaddingValues) {
    val store = LocalStore.current
    val go = LocalGo.current
    var since by rememberSaveable { mutableStateOf("week") }
    var stats by remember { mutableStateOf<Stats?>(null) }
    var error by remember { mutableStateOf<String?>(null) }
    var attempt by remember { mutableIntStateOf(0) }
    var tab by rememberSaveable { mutableIntStateOf(0) }
    LaunchedEffect(since, attempt) {
        stats = null
        try { stats = store.api.stats(since); error = null } catch (e: ApiError) { error = e.message }
    }
    Column(Modifier.fillMaxSize()) {
        PageBar("Your charts")
        Row(Modifier.padding(horizontal = 16.dp), horizontalArrangement = Arrangement.spacedBy(8.dp)) {
            PERIODS.forEach { (k, label) -> FilterChip(selected = since == k, onClick = { since = k }, label = { Text(label) }) }
        }
        val s = stats
        when {
            error != null && s == null -> ErrorRetry(error!!, { attempt++ })
            s == null -> Loading()
            else -> LazyColumn(contentPadding = bottom) {
                item {
                    Row(Modifier.fillMaxWidth().padding(16.dp), horizontalArrangement = Arrangement.spacedBy(10.dp)) {
                        StatTile("Plays", "${s.plays}", Modifier.weight(1f))
                        StatTile("Hours", if (s.minutes >= 600) "${s.minutes / 60}" else "%.1f".format(s.minutes / 60f), Modifier.weight(1f))
                        StatTile("Songs", "${s.tracks}", Modifier.weight(1f))
                    }
                }
                item {
                    Segments(listOf("Songs", "Artists", "Records"), tab, { tab = it },
                        Modifier.padding(horizontal = 16.dp, vertical = 4.dp))
                }
                val rows = when (tab) { 0 -> s.songs; 1 -> s.artists; else -> s.albums }
                val top = rows.maxOfOrNull { it.plays }?.coerceAtLeast(1) ?: 1
                if (rows.isEmpty()) item { Empty("Nothing played in this time.") }
                itemsIndexed(rows, key = { i, r -> "$tab-$i-${r.name}" }) { i, r ->
                    var songMenu by remember { mutableStateOf(false) }
                    if (songMenu && r.track != null) SongSheet(r.track, onDismiss = { songMenu = false })
                    // A song's row keeps the song's menu, on a long press, as every song does.
                    Row(Modifier.fillMaxWidth().combinedClickable(onLongClick = if (tab == 0 && r.track != null) ({ songMenu = true }) else null) {
                        when (tab) {
                            0 -> r.track?.let { t -> store.play(s.songs.mapNotNull { it.track }, s.songs.mapNotNull { it.track }.indexOf(t), "Your charts") }
                            1 -> go.artist(r.name)
                            else -> go.album(r.name, r.sub)
                        }
                    }.padding(horizontal = 16.dp, vertical = 6.dp), verticalAlignment = Alignment.CenterVertically) {
                        Text("${i + 1}", style = MaterialTheme.typography.titleMedium,
                            color = if (i < 3) MaterialTheme.colorScheme.primary else MaterialTheme.colorScheme.onSurfaceVariant,
                            modifier = Modifier.width(32.dp))
                        if (tab == 1) {
                            Box(Modifier.size(44.dp).clip(CircleShape).background(MaterialTheme.colorScheme.secondaryContainer),
                                contentAlignment = Alignment.Center) {
                                Text(r.name.take(1).uppercase(), color = MaterialTheme.colorScheme.onSecondaryContainer)
                            }
                        } else if (r.track != null) TrackArt(r.track, 44.dp)
                        else Artwork(store.api.absolute(r.cover), 44.dp)
                        Spacer(Modifier.width(12.dp))
                        Column(Modifier.weight(1f)) {
                            Text(r.name, style = MaterialTheme.typography.titleSmall, maxLines = 1, overflow = TextOverflow.Ellipsis)
                            r.sub?.takeIf { it.isNotBlank() }?.let {
                                Text(it, style = MaterialTheme.typography.bodySmall, maxLines = 1,
                                    overflow = TextOverflow.Ellipsis, color = MaterialTheme.colorScheme.onSurfaceVariant)
                            }
                            Box(Modifier.padding(top = 4.dp).fillMaxWidth(r.plays / top.toFloat()).height(4.dp)
                                .clip(RoundedCornerShape(2.dp)).background(MaterialTheme.colorScheme.primary.copy(alpha = 0.7f)))
                        }
                        Text("${r.plays}", style = MaterialTheme.typography.labelMedium,
                            color = MaterialTheme.colorScheme.onSurfaceVariant, modifier = Modifier.padding(start = 10.dp))
                    }
                }
            }
        }
    }
}

@Composable
private fun StatTile(label: String, value: String, modifier: Modifier = Modifier) {
    Column(modifier.tonal(corner = 18.dp).padding(14.dp)) {
        Text(value, style = MaterialTheme.typography.headlineSmall, color = MaterialTheme.colorScheme.primary)
        Text(label.uppercase(), style = Kicker, color = MaterialTheme.colorScheme.onSurfaceVariant)
    }
}

/** Songs from outside the library that belong beside one: to play one, or take it in. */
@Composable
fun SimilarScreen(trackId: Int, title: String, bottom: PaddingValues) {
    val store = LocalStore.current
    var hits by remember { mutableStateOf<List<dance.duckduck.wetowl.core.RemoteHit>?>(null) }
    var error by remember { mutableStateOf<String?>(null) }
    LaunchedEffect(trackId) {
        try { hits = store.api.similar(listOf(trackId)); error = null } catch (e: ApiError) { error = e.message }
    }
    Column(Modifier.fillMaxSize()) {
        PageBar("Like “$title”", "Not in your library yet")
        val l = hits
        when {
            l == null -> if (error != null) Empty(error!!) else Loading()
            l.isEmpty() -> Empty("Nothing found to go beside it.")
            else -> LazyColumn(contentPadding = bottom) {
                items(l, key = { it.videoId }) { h ->
                    Row(Modifier.fillMaxWidth().clickable {
                        store.launch { store.play(listOf(store.api.resolve(h)), 0, "Like $title") }
                    }.padding(horizontal = 18.dp, vertical = 7.dp), verticalAlignment = Alignment.CenterVertically) {
                        Artwork(store.api.absolute(h.coverUrl), 48.dp)
                        Spacer(Modifier.width(12.dp))
                        Column(Modifier.weight(1f)) {
                            Text(h.title, maxLines = 1, overflow = TextOverflow.Ellipsis, style = MaterialTheme.typography.titleSmall)
                            Text(listOfNotNull(h.artistLine, h.album).joinToString(" · "), maxLines = 1, overflow = TextOverflow.Ellipsis,
                                style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant)
                        }
                        IconButton(onClick = {
                            store.launch { store.playback.playNext(store.api.resolve(h)); notes(store, "Playing ${h.title} next") }
                        }) { Icon(Icons.Rounded.Add, "Play next", tint = MaterialTheme.colorScheme.primary) }
                    }
                }
            }
        }
    }
}
