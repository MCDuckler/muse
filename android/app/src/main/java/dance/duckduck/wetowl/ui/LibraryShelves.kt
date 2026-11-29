package dance.duckduck.wetowl.ui

import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.navigationBarsPadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.wrapContentSize
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.rounded.PlaylistAdd
import androidx.compose.material.icons.rounded.Edit
import androidx.compose.material.icons.rounded.ExpandMore
import androidx.compose.material.icons.rounded.Favorite
import androidx.compose.material.icons.rounded.Folder
import androidx.compose.material.icons.rounded.FolderOff
import androidx.compose.material.icons.rounded.MoreVert
import androidx.compose.material.icons.rounded.PlayArrow
import androidx.compose.material.icons.rounded.Shuffle
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.ModalBottomSheet
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.rotate
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import dance.duckduck.wetowl.core.Folder
import dance.duckduck.wetowl.core.Playlist
import dance.duckduck.wetowl.core.deleteFolder
import dance.duckduck.wetowl.core.folderTracks
import dance.duckduck.wetowl.core.placePlaylist
import dance.duckduck.wetowl.core.renameFolder

/** How the library's playlists are laid out on their shelves. */
enum class LibrarySort(val id: String, val label: String) {
    HAND("hand", "Your order"),
    RECENT("recent", "Recently opened"),
    ADDED("added", "Recently made"),
    NAME("name", "A to Z"),
    SOURCE("source", "Where they're from");

    companion object {
        fun of(id: String?) = entries.firstOrNull { it.id == id } ?: HAND
    }
}

private fun sourceRank(p: Playlist): Int = when {
    p.saved -> 9
    else -> when (p.kind) {
        "favourites" -> 0; "local" -> 1; "spotify" -> 2; "youtube", "ytmusic" -> 3
        "deezer" -> 4; "soundcloud" -> 5; "bandcamp" -> 6; else -> 7
    }
}

/**
 * One shelf put in order. Favourites first whatever the order: it is the heart, not a
 * list in the race. Pinned lists next — except in your own order, which is yours.
 */
fun shelfOrder(lists: List<Playlist>, sort: LibrarySort): List<Playlist> {
    val byName = compareBy<Playlist> { it.name.lowercase() }
    val by: Comparator<Playlist> = when (sort) {
        LibrarySort.HAND -> compareBy(nullsLast()) { it.placePos }
        LibrarySort.RECENT -> compareByDescending(nullsFirst()) { it.lastOpenedAt }
        LibrarySort.ADDED -> compareByDescending(nullsFirst()) { it.createdAt }
        LibrarySort.NAME -> Comparator { _, _ -> 0 }
        LibrarySort.SOURCE -> compareBy { sourceRank(it) }
    }
    var c = compareByDescending<Playlist> { it.isFavourites }
    if (sort != LibrarySort.HAND) c = c.thenByDescending { it.pinned }
    return lists.sortedWith(c.then(by).then(byName))
}

/** The faces of the first few lists in a folder, two by two; a folder when there are none. */
@Composable
fun FolderFaces(inside: List<Playlist>, size: Dp) {
    val store = LocalStore.current
    val scheme = MaterialTheme.colorScheme
    Box(Modifier.size(size).clip(RoundedCornerShape(14.dp)).background(scheme.surfaceContainerHigh),
        contentAlignment = Alignment.Center) {
        if (inside.isEmpty()) {
            Icon(Icons.Rounded.Folder, null, tint = scheme.primary)
            return@Box
        }
        val half = size / 2
        @Composable
        fun face(p: Playlist?, w: Dp, h: Dp) {
            Box(Modifier.size(w, h).clip(RoundedCornerShape(0.dp)), contentAlignment = Alignment.Center) {
                when {
                    p == null -> Box(Modifier.size(w, h).background(scheme.surfaceContainerHighest))
                    p.isFavourites -> Box(Modifier.size(w, h).background(scheme.primaryContainer),
                        contentAlignment = Alignment.Center) {
                        Icon(Icons.Rounded.Favorite, null, tint = scheme.primary, modifier = Modifier.size(half * 0.5f))
                    }
                    // A square cover in a tall slot shows its middle.
                    else -> Box(Modifier.size(w, h).clip(RoundedCornerShape(0.dp)), contentAlignment = Alignment.Center) {
                        Box(Modifier.wrapContentSize(unbounded = true)) {
                            Artwork(store.api.coverUrl(p), maxOf(w, h), corner = 0.dp)
                        }
                    }
                }
            }
        }
        // As many faces as there are lists, up to four: one fills it, two stand side by side.
        when (inside.size) {
            1 -> face(inside[0], size, size)
            2 -> Row { face(inside[0], half, size); face(inside[1], half, size) }
            else -> Column {
                for (r in 0 until 2) Row { for (c in 0 until 2) face(inside.getOrNull(r * 2 + c), half, half) }
            }
        }
    }
}

/**
 * A folder in the library: its lists' faces, its name, how many. Tapped, it opens in
 * place and its lists stand under it; how it was left is remembered. Lit while a
 * playlist is held over it, to be dropped in.
 */
@Composable
fun FolderCard(f: Folder, inside: List<Playlist>, open: Boolean, lit: Boolean, onToggle: () -> Unit,
               modifier: Modifier = Modifier) {
    val scheme = MaterialTheme.colorScheme
    var menu by remember { mutableStateOf(false) }
    val turn by animateFloatAsState(if (open) 180f else 0f, label = "fold")
    Row(
        modifier.fillMaxWidth().padding(horizontal = 8.dp)
            .clip(RoundedCornerShape(18.dp))
            .background(if (lit) scheme.primaryContainer else Color.Transparent)
            .clickable(onClick = onToggle)
            .padding(start = 10.dp, end = 0.dp, top = 8.dp, bottom = 8.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        FolderFaces(inside, 56.dp)
        Spacer(Modifier.width(14.dp))
        Column(Modifier.weight(1f)) {
            Text(f.name, style = MaterialTheme.typography.titleSmall, maxLines = 1, overflow = TextOverflow.Ellipsis)
            Text(when {
                lit -> "Let go to put it in here"
                inside.isEmpty() -> "Empty · hold a playlist and drop it here"
                inside.size == 1 -> "1 playlist"
                else -> "${inside.size} playlists"
            }, style = MaterialTheme.typography.bodySmall,
                color = if (lit) scheme.primary else scheme.onSurfaceVariant, maxLines = 1)
        }
        Icon(Icons.Rounded.ExpandMore, if (open) "Close folder" else "Open folder",
            tint = scheme.onSurfaceVariant, modifier = Modifier.rotate(turn))
        IconButton(onClick = { menu = true }) { Icon(Icons.Rounded.MoreVert, "Folder options", tint = scheme.onSurfaceVariant) }
    }
    if (menu) FolderSheet(f, inside) { menu = false }
}

/** What can be done with a whole folder. */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
private fun FolderSheet(f: Folder, inside: List<Playlist>, onDismiss: () -> Unit) {
    val store = LocalStore.current
    val go = LocalGo.current
    var dialog by remember { mutableStateOf<String?>(null) }
    fun everything(shuffle: Boolean) = store.launch {
        val all = store.api.folderTracks(f.id)
        if (all.isEmpty()) store.playback.notes.tryEmit("Nothing in it to play")
        else store.play(if (shuffle) all.shuffled() else all, 0, f.name)
    }
    if (dialog == null) ModalBottomSheet(onDismissRequest = onDismiss, containerColor = MaterialTheme.colorScheme.surfaceContainerHigh) {
        Column(Modifier.navigationBarsPadding().padding(bottom = 8.dp)) {
            Row(Modifier.padding(horizontal = 24.dp, vertical = 8.dp), verticalAlignment = Alignment.CenterVertically) {
                FolderFaces(inside, 48.dp)
                Spacer(Modifier.width(14.dp))
                Column {
                    Text(f.name, style = MaterialTheme.typography.titleMedium, maxLines = 1, overflow = TextOverflow.Ellipsis)
                    Text("${inside.size} playlists", style = MaterialTheme.typography.bodySmall,
                        color = MaterialTheme.colorScheme.onSurfaceVariant)
                }
            }
            HorizontalDivider(Modifier.padding(vertical = 6.dp), color = MaterialTheme.colorScheme.outlineVariant)
            if (inside.isNotEmpty()) {
                SheetItem(Icons.Rounded.PlayArrow, "Play everything in it") { everything(false); onDismiss() }
                SheetItem(Icons.Rounded.Shuffle, "Shuffle everything in it") { everything(true); onDismiss() }
            }
            SheetItem(Icons.AutoMirrored.Rounded.PlaylistAdd, "New playlist in here…") { dialog = "new" }
            SheetItem(Icons.Rounded.Edit, "Rename…") { dialog = "rename" }
            SheetItem(Icons.Rounded.FolderOff, "Remove the folder") { dialog = "remove" }
        }
    }
    when (dialog) {
        "new" -> NameDialog("New playlist in ${f.name}", "") { n ->
            if (!n.isNullOrBlank()) store.launch {
                val id = store.api.createPlaylist(n.trim())
                store.api.placePlaylist(id, f.id)
                store.refreshPlaylists(); go.playlist(id)
            }
            onDismiss()
        }
        "rename" -> NameDialog("Rename folder", f.name) { n ->
            if (!n.isNullOrBlank()) store.launch { store.api.renameFolder(f.id, n.trim()); store.refreshPlaylists() }
            onDismiss()
        }
        "remove" -> Confirm("Remove “${f.name}”?", "The playlists in it stay, out of any folder.", "Remove") { yes ->
            if (yes) store.launch { store.api.deleteFolder(f.id); store.refreshPlaylists() }
            onDismiss()
        }
    }
}
