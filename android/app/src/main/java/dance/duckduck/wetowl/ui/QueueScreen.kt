package dance.duckduck.wetowl.ui

import androidx.compose.animation.core.animateFloat
import androidx.compose.runtime.derivedStateOf
import androidx.compose.material.icons.rounded.ArrowDownward
import androidx.compose.material.icons.rounded.ArrowUpward
import androidx.compose.material.icons.rounded.StopCircle
import dance.duckduck.wetowl.ui.theme.tonal

import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.combinedClickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.rounded.ExpandMore
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.statusBarsPadding
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.LazyRow
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.lazy.itemsIndexed
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.rounded.ArrowBack
import androidx.compose.material.icons.rounded.Add
import androidx.compose.material.icons.rounded.Delete
import androidx.compose.material.icons.rounded.DragHandle
import androidx.compose.material.icons.rounded.GraphicEq
import androidx.compose.material.icons.rounded.Groups
import androidx.compose.material.icons.rounded.MoreVert
import androidx.compose.material.icons.rounded.PlayArrow
import androidx.compose.material.icons.rounded.Visibility
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.DropdownMenu
import androidx.compose.material3.DropdownMenuItem
import dance.duckduck.wetowl.core.tuneStation
import androidx.compose.material3.FilledTonalButton
import androidx.compose.material3.FilterChip
import androidx.compose.material3.FilterChipDefaults
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.SwipeToDismissBox
import androidx.compose.material3.SwipeToDismissBoxValue
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.material3.rememberSwipeToDismissBoxState
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import dance.duckduck.wetowl.core.ApiError
import dance.duckduck.wetowl.core.QueueState
import dance.duckduck.wetowl.core.Track
import kotlinx.coroutines.launch
import sh.calvin.reorderable.ReorderableItem
import sh.calvin.reorderable.rememberReorderableLazyListState

/**
 * The queues. The one playing, to reorder and prune while it plays; any other, looked
 * at — and edited — without being put on, until its Play button (or a song in it) is
 * pressed. [overlay] is what floats over the bottom of the screen (the mini player): the
 * list's edge, where a held row starts scrolling it, sits above that, not under it.
 */
@Composable
fun QueueScreen(overlay: Dp) {
    val store = LocalStore.current
    val go = LocalGo.current
    val now by store.playback.now.collectAsState()
    val queues by store.queues.collectAsState()
    var looking by remember { mutableStateOf<Int?>(null) }
    var naming by remember { mutableStateOf<QueueState?>(null) }
    var making by remember { mutableStateOf(false) }
    var jamOpen by remember { mutableStateOf(false) }
    if (jamOpen) JamSheet { jamOpen = false }
    LaunchedEffect(Unit) { store.refreshQueues() }
    val playingId = now.queue?.id

    Column(Modifier.fillMaxSize().statusBarsPadding()) {
        Row(Modifier.padding(start = 20.dp, end = 8.dp, top = 16.dp), verticalAlignment = Alignment.CenterVertically) {
            Text("Queue", style = MaterialTheme.typography.headlineLarge, modifier = Modifier.weight(1f))
            IconButton(onClick = { jamOpen = true }) { Icon(Icons.Rounded.Groups, "Listen together") }
        }
        JamBanner { jamOpen = true }
        val asList = store.prefs.liveChoice("queue_picker", "row").collectAsState().value == "list"
        if (asList) QueueChooser(queues, shownId = looking ?: playingId, playingId = playingId, playingNow = now.playing,
            onPick = { id -> looking = if (id == playingId) null else id },
            onRename = { naming = it }, onLooked = { looking = null }, onNew = { making = true })
        else LazyRow(contentPadding = PaddingValues(horizontal = 16.dp, vertical = 6.dp),
            horizontalArrangement = Arrangement.spacedBy(8.dp)) {
            items(queues, key = { it.id }) { q ->
                QueuePill(q, selected = q.id == (looking ?: playingId), playingNow = now.playing,
                    isPlayingQueue = q.id == playingId,
                    onTap = { looking = if (q.id == playingId) null else q.id },
                    onRename = { naming = q },
                    onLooked = { looking = null })
            }
            item {
                Row(Modifier.clip(RoundedCornerShape(14.dp))
                    .border(1.dp, MaterialTheme.colorScheme.outlineVariant, RoundedCornerShape(14.dp))
                    .clickable { making = true }
                    .padding(horizontal = 12.dp, vertical = 7.dp), verticalAlignment = Alignment.CenterVertically) {
                    Icon(Icons.Rounded.Add, null, Modifier.size(16.dp), tint = MaterialTheme.colorScheme.primary)
                    Spacer(Modifier.width(6.dp))
                    Text("New queue", style = MaterialTheme.typography.labelLarge, color = MaterialTheme.colorScheme.onSurfaceVariant)
                }
            }
        }
        val id = looking
        if (id != null && id != playingId) {
            QueuePreview(id, overlay, onPlayed = { looking = null }, onRename = { naming = it })
        } else {
            PlayingQueue(overlay, onRename = { naming = it })
        }
    }

    naming?.let { q ->
        NameDialog("Rename queue", q.name, onDone = { name ->
            naming = null
            if (name != null && name != q.name) store.launch {
                val updated = store.api.renameQueue(q.id, name)
                store.playback.adopt(updated)
                store.refreshQueues()
            }
        })
    }
    if (making) NameDialog("New queue", "", onDone = { name ->
        making = false
        if (name != null) store.launch {
            val q = store.api.createQueue(name)
            store.refreshQueues()
            // A new queue is empty: put on, it would stop the music. Looked at instead.
            if (playingId == null) store.playback.open(q.id, autoplay = false) else looking = q.id
        }
    })
}

@Composable
private fun PlayingQueue(overlay: Dp, onRename: (QueueState) -> Unit) {
    val store = LocalStore.current
    val go = LocalGo.current
    val now by store.playback.now.collectAsState()
    val stopAfter by store.playback.stopAfterKey.collectAsState()
    val q = now.queue
    if (q == null) {
        Empty("Nothing queued. Play a list, a record or a song, and it shows up here.")
        return
    }
    if (q.items.isEmpty()) {
        Empty("Nothing in “${q.name}” yet. Play a list, a record or a song, or hold its name above to delete it.")
        return
    }
    QueueHeader(
        text = queueLine(q),
        playing = true,
        onPlay = null,
        menu = { close ->
            DropdownMenuItem({ Text("Rename…") }, onClick = { close(); onRename(q) })
            DropdownMenuItem({ Text("Save as playlist") }, onClick = {
                close(); store.launch {
                    store.api.saveQueueAsPlaylist(q.id, q.name); store.refreshPlaylists()
                    store.playback.notes.tryEmit("Saved “${q.name}”")
                }
            })
            val key = "queue:${q.id}"
            val kept = store.offline.kept.collectAsState().value.any { it.key == key }
            DropdownMenuItem({ Text(if (kept) "Stop keeping these on the phone" else "Keep this queue on the phone") }, onClick = {
                close()
                if (kept) store.offline.forget(key) else store.offline.keep(key, q.name, q.items)
            })
            now.track?.let { t ->
                DropdownMenuItem({ Text("Make a station from this song, without playing it") }, onClick = {
                    close(); store.launch { val p = store.api.startStation(trackId = t.id); store.refreshPlaylists(); go.playlist(p.id) }
                })
            }
            q.stationId?.let { sid ->
                listOf(0f to "Station: only songs I have", 0.5f to "Station: mine and new", 1f to "Station: mostly new to me").forEach { (v, label) ->
                    DropdownMenuItem({ Text(label) }, onClick = {
                        close(); store.launch { store.api.tuneStation(sid, v); store.playback.notes.tryEmit("From the next top-up on") }
                    })
                }
            }
            if (q.items.any { it.origin == "radio" }) DropdownMenuItem({ Text("Clear radio tracks") }, onClick = {
                close(); store.playback.clear(origin = "radio")
            })
            DropdownMenuItem({ Text("Clear queue") }, onClick = { close(); store.playback.clear() })
        },
    )
    QueueList(
        rows = q.items,
        litRow = now.row,
        overlay = overlay,
        onTap = { store.playback.jumpTo(it) },
        onMove = { from, to -> store.playback.move(from, to) },
        onRemove = { store.playback.remove(it) },
        onMoveMany = { froms, to -> store.playback.moveMany(froms, to) },
        // Already in this queue: moved, not added again — below the song last added or
        // moved, or just after the song playing, as swipes are set to go.
        onNext = { at ->
            val cur = now.row
            if (at != cur) {
                if (store.prefs.liveChoice(SWIPE_RIGHT, "after_last").value == "after_last") store.playback.moveAfterLast(at)
                else store.playback.move(at, if (at < cur) cur else cur + 1)
            }
        },
        extraActions = { t ->
            val stopping = stopAfter == t.rowKey
            listOf(SheetAction(Icons.Rounded.StopCircle, if (stopping) "Don't stop after this song" else "Stop after this song") {
                store.playback.stopAfter(if (stopping) null else t.rowKey)
            })
        },
        marked = { it.rowKey == stopAfter },
    )
}

/** Another queue, looked at: its rows edited straight on the house, nothing played. */
@Composable
private fun QueuePreview(id: Int, overlay: Dp, onPlayed: () -> Unit, onRename: (QueueState) -> Unit) {
    val store = LocalStore.current
    val scope = rememberCoroutineScope()
    var q by remember(id) { mutableStateOf<QueueState?>(null) }
    var error by remember(id) { mutableStateOf<String?>(null) }
    var confirmDelete by remember { mutableStateOf(false) }
    LaunchedEffect(id) {
        try { q = store.api.queue(id) } catch (e: ApiError) { error = e.message }
    }
    fun take(op: suspend () -> QueueState) = scope.launch {
        try { q = op(); store.refreshQueues() } catch (e: ApiError) {
            store.playback.notes.tryEmit(e.message)
            runCatching { q = store.api.queue(id) }
        }
    }
    val queue = q ?: run {
        if (error != null) ErrorRetry(error!!, { scope.launch { runCatching { q = store.api.queue(id) } } }) else Loading()
        return
    }
    QueueHeader(
        text = "Not playing · " + queueLine(queue),
        playing = false,
        onPlay = if (queue.items.isEmpty()) null else ({
            scope.launch { runCatching { store.playback.open(id) }; onPlayed() }
        }),
        menu = { close ->
            DropdownMenuItem({ Text("Rename…") }, onClick = { close(); onRename(queue) })
            DropdownMenuItem({ Text("Clear queue") }, onClick = { close(); take { store.api.clearQueue(id) } })
            DropdownMenuItem({ Text("Delete this queue") }, onClick = { close(); confirmDelete = true })
        },
    )
    // The delete question is asked whatever the queue holds: an empty one is the one most
    // likely to be deleted (it used to be asked only after the songs, so never for none).
    if (confirmDelete) DeleteQueueDialog(queue, onDismiss = { confirmDelete = false }, onDeleted = onPlayed)
    if (queue.items.isEmpty()) { Empty("Nothing in this queue yet."); return }
    QueueList(
        rows = queue.items,
        litRow = -1,
        overlay = overlay,
        onTap = { row -> scope.launch { runCatching { store.playback.open(id, row = queue.windowFrom + row) }; onPlayed() } },
        onMove = { from, to ->
            q = queue.copy(items = queue.items.toMutableList().apply { add(to, removeAt(from)) })
            take { store.api.moveInQueue(id, queue.windowFrom + from, queue.windowFrom + to) }
        },
        onRemove = { row ->
            q = queue.copy(items = queue.items.filterIndexed { i, _ -> i != row }, total = queue.total - 1)
            take { store.api.removeFromQueue(id, queue.windowFrom + row) }
        },
        onMoveMany = { froms, to ->
            val going = froms.map { queue.items[it] }
            val stay = queue.items.filterIndexed { i, _ -> i !in froms }
            q = queue.copy(items = stay.take(to) + going + stay.drop(to))
            take { store.api.moveManyInQueue(id, froms.map { queue.windowFrom + it }, queue.windowFrom + to) }
        },
    )
}

/** "212 songs · 13 h 40 min": the length added up from the songs (about, when only part is here). */
private fun queueLine(q: QueueState): String {
    val known = q.items.mapNotNull { it.durationMs?.takeIf { d -> d > 0 } }
    val songs = if (q.total == 1) "1 song" else "${q.total} songs"
    if (known.isEmpty()) return songs
    val ms = if (q.isWindowed) known.average() * q.total else known.sum().toDouble()
    val min = (ms / 60_000).toLong()
    val length = if (min >= 60) "${min / 60} h ${min % 60} min" else "$min min"
    return "$songs · ${if (q.isWindowed) "about " else ""}$length"
}

/** Asked before a queue goes: the songs stay, the queue does not. */
@Composable
private fun DeleteQueueDialog(q: QueueState, onDismiss: () -> Unit, onDeleted: () -> Unit = {}) {
    val store = LocalStore.current
    val playing = store.playback.now.collectAsState().value.queue?.id == q.id
    AlertDialog(
        onDismissRequest = onDismiss,
        title = { Text("Delete “${q.name}”?") },
        text = { Text(if (playing) "It is the one playing: the music stops. The songs stay in your library."
            else "The songs stay in your library; only the queue goes.") },
        confirmButton = { TextButton(onClick = {
            onDismiss()
            store.launch {
                store.api.deleteQueue(q.id)
                if (playing) store.playback.forget()
                store.refreshQueues(); onDeleted()
            }
        }) { Text("Delete") } },
        dismissButton = { TextButton(onClick = onDismiss) { Text("Cancel") } },
    )
}

/** A queue's pill: tapped, looked at; held, what can be done to it. */
@OptIn(androidx.compose.foundation.ExperimentalFoundationApi::class)
@Composable
internal fun QueuePill(q: QueueState, selected: Boolean, playingNow: Boolean, isPlayingQueue: Boolean,
                      onTap: () -> Unit, onRename: () -> Unit, onLooked: () -> Unit) {
    val store = LocalStore.current
    val scheme = MaterialTheme.colorScheme
    var menu by remember { mutableStateOf(false) }
    var deleting by remember { mutableStateOf(false) }
    val haptics = androidx.compose.ui.platform.LocalHapticFeedback.current
    Box {
        Row(Modifier.clip(RoundedCornerShape(14.dp))
            .background(if (selected) scheme.primaryContainer else androidx.compose.ui.graphics.Color.Transparent)
            .border(1.dp, when {
                selected -> androidx.compose.ui.graphics.Color.Transparent
                isPlayingQueue -> scheme.primary.copy(alpha = 0.6f)
                else -> scheme.outlineVariant
            }, RoundedCornerShape(14.dp))
            .combinedClickable(onClick = onTap, onLongClick = {
                haptics.performHapticFeedback(androidx.compose.ui.hapticfeedback.HapticFeedbackType.LongPress); menu = true
            })
            .padding(horizontal = 12.dp, vertical = 7.dp), verticalAlignment = Alignment.CenterVertically) {
            // The queue playing is always marked: bars that move while it plays, still while paused.
            if (isPlayingQueue) {
                PlayingBars(playingNow, if (selected) scheme.onPrimaryContainer else scheme.primary)
                Spacer(Modifier.width(6.dp))
            }
            Text(q.sharedFrom?.let { "$it's jam" } ?: "${q.name} · ${q.total}", style = MaterialTheme.typography.labelLarge,
                color = if (selected) scheme.onPrimaryContainer else scheme.onSurfaceVariant)
        }
        DropdownMenu(menu, onDismissRequest = { menu = false }) {
            QueueMenuItems(q, isPlayingQueue, close = { menu = false }, onRename = onRename, onLooked = onLooked,
                onDelete = { deleting = true })
        }
    }
    if (deleting) DeleteQueueDialog(q, onDismiss = { deleting = false }, onDeleted = onLooked)
}

@Composable
private fun QueueHeader(
    text: String,
    playing: Boolean,
    onPlay: (() -> Unit)?,
    menu: @Composable (close: () -> Unit) -> Unit,
) {
    var open by remember { mutableStateOf(false) }
    // A slim line: what the queue is and how long, the play button and the menu small beside it.
    Row(Modifier.fillMaxWidth().height(36.dp).padding(start = 20.dp, end = 6.dp),
        verticalAlignment = Alignment.CenterVertically) {
        if (!playing) Icon(Icons.Rounded.Visibility, null, tint = MaterialTheme.colorScheme.onSurfaceVariant,
            modifier = Modifier.size(16.dp).padding(end = 2.dp))
        Text(text, style = MaterialTheme.typography.labelLarge, color = MaterialTheme.colorScheme.onSurfaceVariant,
            maxLines = 1, overflow = androidx.compose.ui.text.style.TextOverflow.Ellipsis,
            modifier = Modifier.weight(1f).padding(start = if (playing) 0.dp else 6.dp))
        if (onPlay != null) FilledTonalButton(onClick = onPlay, modifier = Modifier.height(30.dp),
            contentPadding = PaddingValues(horizontal = 12.dp)) {
            Icon(Icons.Rounded.PlayArrow, null, Modifier.size(16.dp)); Spacer(Modifier.width(4.dp))
            Text("Play", style = MaterialTheme.typography.labelLarge)
        }
        Box {
            IconButton(onClick = { open = true }, modifier = Modifier.size(36.dp)) {
                Icon(Icons.Rounded.MoreVert, "Queue actions", Modifier.size(20.dp))
            }
            DropdownMenu(open, onDismissRequest = { open = false }) { menu { open = false } }
        }
    }
}

/**
 * Rows to hold by the grip and drag, and to swipe away. While a row is held the order
 * changes on screen as it moves; the house is told once, when it is let go.
 */
@Composable
internal fun QueueList(
    rows: List<Track>,
    litRow: Int,
    overlay: Dp,
    onTap: (Int) -> Unit,
    onMove: ((Int, Int) -> Unit)?,
    onRemove: ((Int) -> Unit)?,
    /** Several rows at once, to [Int] in the list without them: dragging one of a selection brings the rest. */
    onMoveMany: ((List<Int>, Int) -> Unit)? = null,
    /** A row swiped right: on next. The playing queue moves it there; any other list adds it. */
    onNext: ((Int) -> Unit)? = null,
    /** Rows that carry a stop sign: the music ends after them. */
    marked: (Track) -> Boolean = { false },
    header: (androidx.compose.foundation.lazy.LazyListScope.() -> Unit)? = null,
    footer: (androidx.compose.foundation.lazy.LazyListScope.() -> Unit)? = null,
    extraActions: ((Track) -> List<SheetAction>)? = null,
) {
    val store = LocalStore.current
    val picked by store.selection.collectAsState()
    var shown by remember { mutableStateOf(rows) }
    var heldKey by remember { mutableStateOf<String?>(null) }
    var heldFrom by remember { mutableStateOf(-1) }
    // A selection being carried: the rows going with the held one, folded into it.
    var bundle by remember { mutableStateOf<List<Track>>(emptyList()) }
    // The rows of a bundle just let go: put straight in their place (not flown there from
    // where they were folded away) and faded in under the one that carried them.
    var landed by remember { mutableStateOf<Set<String>>(emptySet()) }
    var landAlpha by remember { androidx.compose.runtime.mutableFloatStateOf(1f) }
    LaunchedEffect(landed) {
        if (landed.isEmpty()) return@LaunchedEffect
        androidx.compose.animation.core.animate(0f, 1f, animationSpec = androidx.compose.animation.core.tween(280)) { v, _ -> landAlpha = v }
        landed = emptySet()
    }
    // Taken again whenever the list changes and whenever a row is let go: a drop that sends
    // no move (or one turned down) otherwise left the screen in the dragged order while the
    // list itself was not, and every drag after it was read against rows that weren't there.
    // Rows swiped away: gone from the screen at once, and kept out until the list itself
    // no longer has them (the house's answer), so they never flash back in the meantime.
    var gone by remember { mutableStateOf<Set<String>>(emptySet()) }
    LaunchedEffect(rows, heldKey) {
        if (gone.isNotEmpty()) gone = gone.filter { k -> rows.any { it.rowKey == k } }.toSet()
        if (heldKey == null) shown = rows.filter { it.rowKey !in gone }
    }
    // What the rows' own callbacks read, always as of now. A row's grip keeps the callbacks
    // it was first given, and reading the list through them gave the order from before the
    // last move: let go, the row's old place was sent, and the house moved its neighbour.
    val rowsNow by androidx.compose.runtime.rememberUpdatedState(rows)
    val moveNow by androidx.compose.runtime.rememberUpdatedState(onMove)
    val moveManyNow by androidx.compose.runtime.rememberUpdatedState(onMoveMany)
    val removeNow by androidx.compose.runtime.rememberUpdatedState(onRemove)
    val nextNow by androidx.compose.runtime.rememberUpdatedState(onNext)
    val afterLast = swipeAfterLast()
    val tapNow by androidx.compose.runtime.rememberUpdatedState(onTap)
    val list = rememberLazyListState()
    val reorder = rememberReorderableLazyListState(
        list,
        // The edge a held row scrolls the list at is above the mini player, where a
        // finger can actually reach — not the bottom of the screen under it.
        scrollThresholdPadding = PaddingValues(bottom = overlay),
    ) { from, to ->
        val f = shown.indexOfFirst { it.rowKey == from.key }
        val t = shown.indexOfFirst { it.rowKey == to.key }
        if (f >= 0 && t >= 0) shown = shown.toMutableList().apply { add(t, removeAt(f)) }
    }
    LaunchedEffect(Unit) { if (litRow > 3 && header == null) list.scrollToItem(litRow - 2) }
    val density = when (store.prefs.liveChoice("queue_rows", "roomy").collectAsState().value) {
        "dense" -> 2; "compact" -> 1; else -> 0
    }
    val lengths by store.prefs.liveFlag("song_lengths", false).collectAsState()
    // Where the song playing is, and whether it is on screen: scrolled away from, a button
    // appears that goes back to it, pointing the way it is.
    val litKey = rows.getOrNull(litRow)?.rowKey
    val litAt = if (header == null && litKey != null) shown.indexOfFirst { it.rowKey == litKey } else -1
    val away by remember(litAt) {
        derivedStateOf {
            if (litAt < 0) 0 else {
                val seen = list.layoutInfo.visibleItemsInfo
                when {
                    seen.isEmpty() -> 0
                    litAt < seen.first().index -> -1
                    litAt > seen.last().index -> 1
                    else -> 0
                }
            }
        }
    }
    val scope = rememberCoroutineScope()
    Box(Modifier.fillMaxSize()) {
    // Room above the first row, so the fade at the top lies over nothing rather than over it.
    LazyColumn(state = list, contentPadding = PaddingValues(start = 8.dp, end = 8.dp, top = 14.dp, bottom = overlay + 16.dp),
        modifier = Modifier.fillMaxSize()) {
        header?.invoke(this)
        itemsIndexed(shown, key = { _, t -> t.rowKey }) { i, t ->
            val landing = t.rowKey in landed
            ReorderableItem(reorder, key = t.rowKey, enabled = onMove != null,
                animateItemModifier = if (landing) Modifier else Modifier.animateItem()) { dragging ->
                val at = { rowsNow.indexOfFirst { it.rowKey == t.rowKey } }
                // Folded into the row being carried: drawn as nothing until it is let go.
                if (bundle.size > 1 && t.rowKey != heldKey && bundle.any { it.rowKey == t.rowKey }) {
                    Spacer(Modifier.height(0.dp))
                    return@ReorderableItem
                }
                SwipeRow(
                    onNext = if (picked.isNotEmpty()) null else ({
                        val i = at()
                        if (i >= 0) {
                            val n = nextNow
                            if (n != null) {
                                n(i)
                                store.playback.notes.tryEmit((if (afterLast) "After the last: " else "Playing next: ") + rowsNow[i].name)
                            } else swipeAdd(store, listOf(rowsNow[i]), rowsNow[i].name)
                        }
                    }),
                    afterLast = afterLast,
                    onRemove = if (onRemove == null) null else ({
                        val i = at()
                        if (i >= 0) {
                            gone = gone + t.rowKey
                            shown = shown.filter { it.rowKey != t.rowKey }
                            removeNow?.invoke(i)
                        }
                    }),
                ) {
                    Box(Modifier.then(if (landing) Modifier.graphicsLayer { alpha = landAlpha } else Modifier)
                        .background(if (dragging) MaterialTheme.colorScheme.surfaceContainerHighest
                        else MaterialTheme.colorScheme.background, RoundedCornerShape(16.dp))) {
                        // The row stays under the bundle while it is carried: its handle is what the
                        // finger is holding, and taking it away mid-drag ends the drag right there.
                        SongRow(
                            t,
                            onClick = { tapNow(rowsNow.indexOfFirst { it.rowKey == t.rowKey }.coerceAtLeast(0)) },
                            lit = t.rowKey == rows.getOrNull(litRow)?.rowKey,
                            extraActions = extraActions?.invoke(t).orEmpty(),
                            swipeNext = false,
                            density = density,
                            showLength = lengths,
                            trailing = if (marked(t)) {{
                                Icon(Icons.Rounded.StopCircle, "The music stops after this one",
                                    tint = MaterialTheme.colorScheme.primary, modifier = Modifier.size(20.dp))
                            }} else null,
                            end = if (onMove == null) null else {{
                                Icon(Icons.Rounded.DragHandle, "Hold to move",
                                    tint = MaterialTheme.colorScheme.outline,
                                    modifier = Modifier.draggableHandle(
                                        onDragStarted = {
                                            heldKey = t.rowKey; heldFrom = rowsNow.indexOfFirst { it.rowKey == t.rowKey }
                                            // One of several picked: the others fold into it and travel with it.
                                            val keys = picked.map { it.rowKey }.toSet()
                                            val going = rowsNow.filter { it.rowKey in keys }
                                            // The list itself is left alone while held (changing it under the
                                            // drag is what froze it): the others are drawn as nothing.
                                            if (moveManyNow != null && going.size > 1 && t.rowKey in keys) bundle = going
                                        },
                                        onDragStopped = {
                                            val others = bundle.map { it.rowKey }.toSet() - setOfNotNull(heldKey)
                                            val to = shown.filter { it.rowKey !in others }.indexOfFirst { it.rowKey == heldKey }
                                            if (bundle.size > 1) {
                                                // Where it lands among the rows that stayed, as the house reads it.
                                                val froms = bundle.map { b -> rowsNow.indexOfFirst { it.rowKey == b.rowKey } }
                                                    .filter { it >= 0 }.sorted()
                                                val stay = rowsNow.filter { r -> bundle.none { it.rowKey == r.rowKey } }
                                                if (to >= 0) {
                                                    landAlpha = 0f
                                                    landed = others
                                                    shown = stay.take(to) + bundle + stay.drop(to)
                                                    moveManyNow?.invoke(froms, to)
                                                } else shown = rowsNow
                                                // They stay picked: moved together, they may well go on together.
                                                bundle = emptyList()
                                            } else {
                                                // Where it landed, read by the row it now sits under rather than
                                                // by number: the list may have changed underneath while it was held.
                                                val at = shown.indexOfFirst { it.rowKey == heldKey }
                                                val above = shown.getOrNull(at - 1)?.rowKey
                                                val rest = rowsNow.filter { it.rowKey != heldKey }
                                                val under = if (above == null) -1 else rest.indexOfFirst { it.rowKey == above }
                                                val dest = if (above == null) 0 else if (under >= 0) under + 1 else at.coerceIn(0, rest.size)
                                                val from = rowsNow.indexOfFirst { it.rowKey == heldKey }
                                                if (at >= 0 && from >= 0 && dest != from) moveNow?.invoke(from, dest)
                                            }
                                            heldKey = null
                                        },
                                    ).padding(start = 2.dp, end = 4.dp).size(22.dp))
                            }},
                        )
                        if (bundle.size > 1 && t.rowKey == heldKey) Bundle(bundle, density, Modifier.matchParentSize())
                    }
                }
            }
        }
        footer?.invoke(this)
    }
    // The top edge fades as the bottom one does: rows slide under softly instead of being cut.
    Box(Modifier.align(Alignment.TopCenter).fillMaxWidth().height(16.dp)
        .background(androidx.compose.ui.graphics.Brush.verticalGradient(
            listOf(MaterialTheme.colorScheme.background, androidx.compose.ui.graphics.Color.Transparent))))
    androidx.compose.animation.AnimatedVisibility(away != 0,
        modifier = Modifier.align(Alignment.BottomEnd).padding(end = 16.dp, bottom = overlay + 16.dp),
        enter = androidx.compose.animation.fadeIn() + androidx.compose.animation.scaleIn(initialScale = 0.8f),
        exit = androidx.compose.animation.fadeOut() + androidx.compose.animation.scaleOut(targetScale = 0.8f)) {
        androidx.compose.material3.ExtendedFloatingActionButton(
            onClick = { scope.launch { list.animateScrollToItem((litAt - 2).coerceAtLeast(0)) } },
            icon = { Icon(if (away < 0) Icons.Rounded.ArrowUpward else Icons.Rounded.ArrowDownward, null) },
            text = { Text("Playing now") },
            containerColor = MaterialTheme.colorScheme.primaryContainer,
            contentColor = MaterialTheme.colorScheme.onPrimaryContainer,
        )
    }
    }
}

@Composable
fun NameDialog(title: String, initial: String, onDone: (String?) -> Unit) {
    var name by remember { mutableStateOf(initial) }
    AlertDialog(
        onDismissRequest = { onDone(null) },
        title = { Text(title) },
        text = { OutlinedTextField(name, { name = it }, singleLine = true) },
        confirmButton = { TextButton(enabled = name.isNotBlank(), onClick = { onDone(name.trim()) }) { Text("OK") } },
        dismissButton = { TextButton(onClick = { onDone(null) }) { Text("Cancel") } },
    )
}

/** Several songs being carried, drawn as one thing: a little stack of their covers and how many. */
@Composable
internal fun Bundle(tracks: List<Track>, density: Int, modifier: Modifier) {
    val covers = tracks.take(3)
    val art = when (density) { 2 -> 34.dp; 1 -> 40.dp; else -> 48.dp }
    Row(modifier.clip(RoundedCornerShape(16.dp)).background(MaterialTheme.colorScheme.surfaceContainerHighest)
        .padding(horizontal = 10.dp), verticalAlignment = Alignment.CenterVertically) {
        Box(Modifier.width(art + 10.dp * (covers.size - 1)).height(art)) {
            for (i in covers.indices.reversed()) {
                Box(Modifier.padding(start = 10.dp * i)) { TrackArt(covers[i], art) }
            }
        }
        Spacer(Modifier.width(14.dp))
        Column(Modifier.weight(1f)) {
            Text("${tracks.size} songs", style = MaterialTheme.typography.titleSmall)
            Text(tracks.first().name + " and ${tracks.size - 1} more", style = MaterialTheme.typography.bodySmall,
                color = MaterialTheme.colorScheme.onSurfaceVariant, maxLines = 1,
                overflow = androidx.compose.ui.text.style.TextOverflow.Ellipsis)
        }
        Icon(Icons.Rounded.DragHandle, null, tint = MaterialTheme.colorScheme.outline)
    }
}

/** What can be done to a queue, from its pill or its row in the list. */
@Composable
private fun QueueMenuItems(q: QueueState, isPlayingQueue: Boolean, close: () -> Unit, onRename: () -> Unit,
                           onLooked: () -> Unit, onDelete: () -> Unit) {
    val store = LocalStore.current
    if (!isPlayingQueue && q.total > 0) DropdownMenuItem({ Text("Play") }, onClick = {
        close(); store.launch { store.playback.open(q.id); onLooked() }
    })
    if (q.sharedFrom == null) DropdownMenuItem({ Text("Rename…") }, onClick = { close(); onRename() })
    if (q.total > 0) DropdownMenuItem({ Text("Save as playlist") }, onClick = {
        close(); store.launch {
            store.api.saveQueueAsPlaylist(q.id, q.name); store.refreshPlaylists()
            store.playback.notes.tryEmit("Saved “${q.name}”")
        }
    })
    if (q.total > 0 && q.sharedFrom == null) DropdownMenuItem({ Text("Clear") }, onClick = {
        close()
        if (isPlayingQueue) store.playback.clear() else store.launch { store.api.clearQueue(q.id); store.refreshQueues() }
    })
    if (q.sharedFrom == null) DropdownMenuItem({ Text("Delete…") }, onClick = { close(); onDelete() })
}

/** Three little bars: dancing while the music plays, at rest while it is paused. */
@Composable
internal fun PlayingBars(playing: Boolean, color: androidx.compose.ui.graphics.Color, size: Dp = 14.dp) {
    // Dancing only while the music plays and the phone is not saving battery: the
    // transition used to run while paused too, redrawing three resting bars every frame.
    val dancing = playing && !rememberStillness()
    // Read only in the drawing below, so a frame redraws the bars and recomposes nothing.
    val phase = if (dancing) {
        val t = androidx.compose.animation.core.rememberInfiniteTransition(label = "bars")
        t.animateFloat(0f, (2 * Math.PI).toFloat(),
            androidx.compose.animation.core.infiniteRepeatable(androidx.compose.animation.core.tween(1100,
                easing = androidx.compose.animation.core.LinearEasing)), label = "phase")
    } else null
    androidx.compose.foundation.Canvas(Modifier.size(size)) {
        val w = this.size.width / 5f
        for (i in 0 until 3) {
            val p = phase?.value
            val f = if (p != null) 0.35f + 0.65f * (0.5f + 0.5f * kotlin.math.sin(p * (1f + i * 0.37f) + i * 1.9f))
                else listOf(0.45f, 0.75f, 0.55f)[i]
            val h = this.size.height * f
            drawRoundRect(color, topLeft = androidx.compose.ui.geometry.Offset(w * (i * 2f), this.size.height - h),
                size = androidx.compose.ui.geometry.Size(w, h),
                cornerRadius = androidx.compose.ui.geometry.CornerRadius(w / 2f))
        }
    }
}

private fun queueTitle(q: QueueState) = q.sharedFrom?.let { "$it’s jam" } ?: q.name

/**
 * The queues as one line that opens into a list: the queue shown, and whether it is the one
 * playing; tapped, every queue underneath, one per row, the one playing marked, to pick from.
 */
@OptIn(androidx.compose.foundation.ExperimentalFoundationApi::class)
@Composable
private fun QueueChooser(queues: List<QueueState>, shownId: Int?, playingId: Int?, playingNow: Boolean,
                         onPick: (Int) -> Unit, onRename: (QueueState) -> Unit, onLooked: () -> Unit, onNew: () -> Unit) {
    val scheme = MaterialTheme.colorScheme
    var open by remember { mutableStateOf(false) }
    val shown = queues.firstOrNull { it.id == shownId }
    val turn by androidx.compose.animation.core.animateFloatAsState(if (open) 180f else 0f, label = "chevron")
    // A raised glass block like every other box: lit along its top edge.
    Column(Modifier.padding(horizontal = 16.dp, vertical = 6.dp)
        .tonal(corner = 18.dp, color = scheme.surfaceContainer)) {
        Row(Modifier.fillMaxWidth().clickable { open = !open }.padding(horizontal = 14.dp, vertical = 10.dp),
            verticalAlignment = Alignment.CenterVertically) {
            if (shown != null && shown.id == playingId) { PlayingBars(playingNow, scheme.primary); Spacer(Modifier.width(8.dp)) }
            Text(shown?.let(::queueTitle) ?: "Queues", style = MaterialTheme.typography.titleSmall, maxLines = 1,
                overflow = androidx.compose.ui.text.style.TextOverflow.Ellipsis, modifier = Modifier.weight(1f, fill = false))
            if (shown != null) Text(if (shown.id == playingId) "  ·  playing" else "  ·  not playing",
                style = MaterialTheme.typography.labelMedium, maxLines = 1,
                color = if (shown.id == playingId) scheme.primary else scheme.onSurfaceVariant)
            Spacer(Modifier.weight(1f))
            Text("${queues.size} queues", style = MaterialTheme.typography.labelMedium, color = scheme.onSurfaceVariant)
            Icon(Icons.Rounded.ExpandMore, if (open) "Close the list of queues" else "Show all queues",
                tint = scheme.onSurfaceVariant, modifier = Modifier.padding(start = 4.dp).size(22.dp)
                    .graphicsLayer { rotationZ = turn })
        }
        androidx.compose.animation.AnimatedVisibility(open,
            enter = androidx.compose.animation.expandVertically(expandFrom = Alignment.Top) + androidx.compose.animation.fadeIn(),
            exit = androidx.compose.animation.shrinkVertically(shrinkTowards = Alignment.Top) + androidx.compose.animation.fadeOut()) {
            Column(Modifier.heightIn(max = 360.dp).verticalScroll(androidx.compose.foundation.rememberScrollState())) {
                for (q in queues) {
                    var menu by remember { mutableStateOf(false) }
                    var deleting by remember { mutableStateOf(false) }
                    val isPlaying = q.id == playingId
                    val isShown = q.id == shownId
                    Box {
                        Row(Modifier.fillMaxWidth()
                            .background(if (isShown) scheme.primaryContainer.copy(alpha = 0.55f) else androidx.compose.ui.graphics.Color.Transparent)
                            .combinedClickable(onClick = { onPick(q.id); open = false }, onLongClick = { menu = true })
                            .padding(start = 14.dp, end = 4.dp, top = 4.dp, bottom = 4.dp),
                            verticalAlignment = Alignment.CenterVertically) {
                            Box(Modifier.width(24.dp)) { if (isPlaying) PlayingBars(playingNow, scheme.primary) }
                            Column(Modifier.weight(1f)) {
                                Text(queueTitle(q), style = MaterialTheme.typography.bodyLarge, maxLines = 1,
                                    overflow = androidx.compose.ui.text.style.TextOverflow.Ellipsis,
                                    color = if (isPlaying) scheme.primary else scheme.onSurface)
                                Text((if (q.total == 1) "1 song" else "${q.total} songs") + if (isPlaying) " · playing" else "",
                                    style = MaterialTheme.typography.bodySmall, color = scheme.onSurfaceVariant)
                            }
                            IconButton(onClick = { menu = true }) { Icon(Icons.Rounded.MoreVert, "What to do with ${q.name}") }
                        }
                        DropdownMenu(menu, onDismissRequest = { menu = false }) {
                            QueueMenuItems(q, isPlaying, close = { menu = false }, onRename = { onRename(q) },
                                onLooked = onLooked, onDelete = { deleting = true })
                        }
                    }
                    if (deleting) DeleteQueueDialog(q, onDismiss = { deleting = false }, onDeleted = onLooked)
                }
                Row(Modifier.fillMaxWidth().clickable { open = false; onNew() }.padding(horizontal = 14.dp, vertical = 12.dp),
                    verticalAlignment = Alignment.CenterVertically) {
                    Icon(Icons.Rounded.Add, null, Modifier.size(18.dp), tint = scheme.primary)
                    Spacer(Modifier.width(8.dp))
                    Text("New queue", style = MaterialTheme.typography.labelLarge, color = scheme.onSurfaceVariant)
                }
            }
        }
    }
}
