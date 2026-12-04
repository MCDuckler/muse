package dance.duckduck.wetowl.ui

import androidx.compose.runtime.mutableFloatStateOf
import androidx.compose.material.icons.rounded.Delete
import kotlinx.coroutines.launch
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.foundation.layout.offset
import androidx.compose.ui.layout.onSizeChanged
import androidx.compose.foundation.gestures.draggable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.material.icons.rounded.SkipNext
import androidx.compose.material.icons.rounded.LowPriority
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.rememberSwipeToDismissBoxState
import androidx.compose.material3.SwipeToDismissBoxValue
import androidx.compose.material3.SwipeToDismissBox
import androidx.compose.foundation.background
import androidx.compose.foundation.combinedClickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.rounded.CloudDownload
import androidx.compose.material.icons.rounded.ErrorOutline
import androidx.compose.material.icons.rounded.GraphicEq
import androidx.compose.material.icons.rounded.MoreVert
import androidx.compose.material.icons.rounded.MusicNote
import androidx.compose.material.icons.rounded.Check
import androidx.compose.material.icons.rounded.OfflinePin
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.FilledTonalButton
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.compositionLocalOf
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.lerp
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import coil3.compose.AsyncImage
import dance.duckduck.wetowl.Store
import dance.duckduck.wetowl.core.Track
import dance.duckduck.wetowl.ui.theme.Kicker

val LocalStore = compositionLocalOf<Store> { error("no store") }

/** Where a screen can go: the app's navigation, handed down. */
interface Go {
    fun artist(name: String, act: String? = null)
    fun album(name: String?, artist: String?, remoteId: String? = null)
    fun playlist(id: Int)
    fun queue()
    fun settings()
    fun back()
    fun web(url: String)
    /** Any other page, by its route: "history", "folder/3", "smart/never"… */
    fun open(route: String)
}

val LocalGo = compositionLocalOf<Go> { error("no navigation") }

fun parseHex(hex: String?): Color? = runCatching {
    val h = hex?.removePrefix("#") ?: return null
    if (h.length != 6) return null
    Color(0xFF000000 or h.toLong(16))
}.getOrNull()

/**
 * A cover. Until it arrives (and when there is none) a wash of the cover's own colour,
 * or the accent's, with a note on it — never a grey square.
 */
@Composable
fun Artwork(
    url: String?,
    size: Dp,
    modifier: Modifier = Modifier,
    corner: Dp = 10.dp,
    colour: String? = null,
) {
    val scheme = MaterialTheme.colorScheme
    val wash = parseHex(colour) ?: scheme.primary
    Box(
        modifier
            .size(size)
            .clip(RoundedCornerShape(corner))
            .background(Brush.linearGradient(listOf(lerp(scheme.surface, wash, 0.45f), lerp(scheme.surface, wash, 0.15f)))),
        contentAlignment = Alignment.Center,
    ) {
        if (url == null) {
            Icon(Icons.Rounded.MusicNote, null, tint = lerp(wash, Color.White, 0.4f).copy(alpha = 0.7f),
                modifier = Modifier.size(size * 0.38f))
        } else {
            AsyncImage(model = url, contentDescription = null, contentScale = ContentScale.Crop,
                modifier = Modifier.fillMaxSize())
        }
    }
}

@Composable
fun TrackArt(t: Track, size: Dp, modifier: Modifier = Modifier, corner: Dp = 10.dp, small: Boolean = true) {
    val store = LocalStore.current
    Artwork(store.api.coverUrl(t, small), size, modifier, corner, t.coverColor)
}

fun formatTime(ms: Long?): String {
    if (ms == null || ms <= 0) return ""
    val s = ms / 1000
    return if (s >= 3600) "%d:%02d:%02d".format(s / 3600, s / 60 % 60, s % 60) else "%d:%02d".format(s / 60, s % 60)
}

/**
 * A song, the same in every list: cover, name, who, and what it is doing. The song
 * playing is lit with the accent; one still on its way says so.
 */
@Composable
fun SongRow(
    track: Track,
    onClick: () -> Unit,
    modifier: Modifier = Modifier,
    lit: Boolean = false,
    leading: (@Composable () -> Unit)? = null,
    trailing: (@Composable () -> Unit)? = null,
    showMenu: Boolean = true,
    subtitle: String? = null,
    extraActions: List<SheetAction> = emptyList(),
    /** After the menu, at the very edge: a list that can be rearranged puts its handle here. */
    end: (@Composable () -> Unit)? = null,
    /** Swiped right, the song goes on next. Off where the list does its own swiping. */
    swipeNext: Boolean = true,
    /** How tightly the row sits: 0 roomy, 1 compact, 2 dense. The cover stays, smaller. */
    density: Int = 0,
    /** The song's length at the end of the row (a setting, for queues and playlists). */
    showLength: Boolean = false,
) = dance.duckduck.wetowl.ui.theme.Wave { wave ->
    val art = when (density) { 2 -> 34.dp; 1 -> 40.dp; else -> 48.dp }
    val store = LocalStore.current
    val edits by store.edited.collectAsState()
    val t = edits[track.id]?.let { store.edited(track) } ?: track
    val fetching = if (!t.isReady && !t.isFailed) store.fetching.collectAsState().value[t.id] else null
    val scheme = MaterialTheme.colorScheme
    var menu by remember { mutableStateOf(false) }
    val picked by store.selection.collectAsState()
    val haptics = androidx.compose.ui.platform.LocalHapticFeedback.current
    val selecting = picked.isNotEmpty()
    val isPicked = selecting && picked.any { it.rowKey == track.rowKey }
    val row: @Composable () -> Unit = {
        Row(
            modifier
                .then(wave)
                .fillMaxWidth()
                .clip(RoundedCornerShape(16.dp))
                .background(when {
                    isPicked -> scheme.secondaryContainer
                    lit -> scheme.primary.copy(alpha = 0.10f)
                    else -> Color.Transparent
                })
                .combinedClickable(
                    onClick = { if (selecting) store.toggleSelected(track) else onClick() },
                    onLongClick = {
                        if (showMenu) {
                            haptics.performHapticFeedback(androidx.compose.ui.hapticfeedback.HapticFeedbackType.LongPress)
                            store.toggleSelected(track)
                        }
                    })
                .padding(horizontal = 10.dp, vertical = when (density) { 2 -> 2.dp; 1 -> 4.dp; else -> 7.dp }),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            leading?.invoke()
            Box(contentAlignment = Alignment.Center) {
                TrackArt(t, art, corner = if (density == 2) 7.dp else 10.dp)
                if (isPicked) {
                    Box(Modifier.size(art).clip(RoundedCornerShape(10.dp)).background(scheme.primary.copy(alpha = 0.85f)))
                    Icon(Icons.Rounded.Check, "Picked", tint = scheme.onPrimary, modifier = Modifier.size(24.dp))
                } else if (lit) {
                    Box(Modifier.size(art).clip(RoundedCornerShape(10.dp)).background(Color.Black.copy(alpha = 0.45f)))
                    Icon(Icons.Rounded.GraphicEq, null, tint = scheme.primary, modifier = Modifier.size(22.dp))
                }
            }
            Spacer(Modifier.width(12.dp))
            Column(Modifier.weight(1f)) {
                Text(t.name, maxLines = 1, overflow = TextOverflow.Ellipsis,
                    style = if (density == 2) MaterialTheme.typography.bodyMedium else MaterialTheme.typography.titleSmall,
                    color = when {
                        lit -> scheme.primary
                        t.isFailed -> scheme.onSurfaceVariant
                        else -> scheme.onSurface
                    })
                Row(verticalAlignment = Alignment.CenterVertically) {
                    if (!t.isReady && !t.isFailed) {
                        Icon(Icons.Rounded.CloudDownload, null, tint = scheme.primary.copy(alpha = 0.8f),
                            modifier = Modifier.size(13.dp).padding(end = 3.dp))
                    }
                    if (t.id in store.offline.onPhone.collectAsState().value) {
                        Icon(Icons.Rounded.OfflinePin, "On this phone", tint = scheme.primary,
                            modifier = Modifier.size(13.dp).padding(end = 3.dp))
                    }
                    if (t.isFailed) {
                        Icon(Icons.Rounded.ErrorOutline, null, tint = scheme.error,
                            modifier = Modifier.size(13.dp).padding(end = 3.dp))
                    }
                    Text(
                        subtitle ?: when {
                            t.isFailed -> t.failReason ?: "Could not be fetched"
                            fetching != null -> fetching.percent?.let { "Fetching · ${it.toInt()}%" }
                                ?: "Fetching · ${fetching.stage.replace('_', ' ')}"
                            else -> listOfNotNull(t.artistLine, t.album?.takeIf { it.isNotBlank() && it != t.name })
                                .joinToString(" · ")
                        },
                        maxLines = 1, overflow = TextOverflow.Ellipsis,
                        style = if (density == 2) MaterialTheme.typography.labelSmall else MaterialTheme.typography.bodySmall,
                        color = scheme.onSurfaceVariant)
                }
            }
            // No running time on every row: a list of songs reads cleaner without a column
            // of numbers down its side, and the player says how long the song is.
            if (showLength) t.durationMs?.takeIf { it > 0 }?.let { ms ->
                Text(formatTime(ms), style = MaterialTheme.typography.labelMedium, color = scheme.onSurfaceVariant,
                    modifier = Modifier.padding(start = 6.dp, end = 2.dp))
            }
            trailing?.invoke()
            if (showMenu) {
                // Smaller in the tighter sizes: the button's touch area is what kept every row tall.
                IconButton(onClick = { menu = true }, modifier = Modifier.size(when (density) { 2 -> 32.dp; 1 -> 40.dp; else -> 48.dp })) {
                    Icon(Icons.Rounded.MoreVert, "More", tint = scheme.onSurfaceVariant)
                }
            }
            end?.invoke()
        }
    }
    if (swipeNext && !selecting) SwipeRow(onNext = { swipeAdd(store, listOf(t), t.name) },
        afterLast = swipeAfterLast()) { row() } else row()
    if (menu) SongSheet(t, onDismiss = { menu = false }, extra = extraActions)
}

@Composable
fun SectionLabel(text: String, modifier: Modifier = Modifier, action: (@Composable () -> Unit)? = null) {
    Row(modifier.fillMaxWidth().padding(start = 20.dp, end = 12.dp, top = 22.dp, bottom = 8.dp),
        verticalAlignment = Alignment.CenterVertically) {
        Text(text.uppercase(), style = Kicker, color = MaterialTheme.colorScheme.onSurfaceVariant,
            modifier = Modifier.weight(1f))
        action?.invoke()
    }
}

@Composable
fun Loading(modifier: Modifier = Modifier) {
    Box(modifier.fillMaxWidth().padding(48.dp), contentAlignment = Alignment.Center) {
        CircularProgressIndicator(strokeWidth = 3.dp, modifier = Modifier.size(32.dp))
    }
}

@Composable
fun ErrorRetry(message: String, onRetry: () -> Unit, modifier: Modifier = Modifier) {
    Column(modifier.fillMaxWidth().padding(32.dp), horizontalAlignment = Alignment.CenterHorizontally,
        verticalArrangement = Arrangement.spacedBy(12.dp)) {
        Text(message, style = MaterialTheme.typography.bodyMedium, color = MaterialTheme.colorScheme.onSurfaceVariant)
        FilledTonalButton(onClick = onRetry) { Text("Try again") }
    }
}

@Composable
fun Empty(text: String, modifier: Modifier = Modifier) {
    Text(text, style = MaterialTheme.typography.bodyMedium, color = MaterialTheme.colorScheme.onSurfaceVariant,
        fontWeight = FontWeight.Medium, modifier = modifier.fillMaxWidth().padding(32.dp))
}

/**
 * A row that can be swiped. Right, it travels a third of the way and no further, and
 * letting go once it is most of the way there puts the song on next; it springs back
 * either way. Left (where there is something to take it off), it goes all the way and
 * is taken off.
 */
@Composable
fun SwipeRow(onNext: (() -> Unit)?, onRemove: (() -> Unit)? = null, afterLast: Boolean = false,
             content: @Composable () -> Unit) {
    // The pull is kept as a plain number, moved straight by the finger: no coroutine per
    // movement, so nothing can land after letting go and leave the row stuck out.
    var pull by remember { mutableFloatStateOf(0f) }
    var width by remember { mutableStateOf(1) }
    val haptics = androidx.compose.ui.platform.LocalHapticFeedback.current
    val reach = width / 3f
    val nextAt = reach * 0.8f
    val removeAt = width * 0.4f
    val give = with(androidx.compose.ui.platform.LocalDensity.current) { 22.dp.toPx() }
    // Where the row is drawn for a pull: free up to a third of the way, then stiff — past
    // it every bit of pull moves the row less, and never more than a little further.
    fun shown(raw: Float): Float = when {
        raw > reach -> reach + give * (1f - 1f / (1f + (raw - reach) / (give * 3f)))
        else -> raw
    }
    Box(Modifier.onSizeChanged { width = it.width.coerceAtLeast(1) }
        .draggable(
            orientation = androidx.compose.foundation.gestures.Orientation.Horizontal,
            enabled = onNext != null || onRemove != null,
            state = androidx.compose.foundation.gestures.rememberDraggableState { d ->
                val was = pull
                val now = (was + d).coerceIn(if (onRemove != null) -width.toFloat() else 0f, if (onNext != null) width.toFloat() else 0f)
                if ((was < nextAt) != (now < nextAt) || (was > -removeAt) != (now > -removeAt))
                    haptics.performHapticFeedback(androidx.compose.ui.hapticfeedback.HapticFeedbackType.SegmentTick)
                pull = now
            },
            onDragStopped = { v ->
                val from = pull
                when {
                    onNext != null && from >= nextAt -> {
                        onNext()
                        androidx.compose.animation.core.animate(from, 0f,
                            animationSpec = androidx.compose.animation.core.spring(dampingRatio = 0.75f, stiffness = 700f)) { x, _ -> pull = x }
                    }
                    onRemove != null && (from <= -removeAt || v < -2500f) -> {
                        androidx.compose.animation.core.animate(from, -width.toFloat(),
                            animationSpec = androidx.compose.animation.core.tween(140)) { x, _ -> pull = x }
                        // Left where it went, off the side: the list takes the row out from
                        // here. Put back first, it showed again until the house had answered.
                        pull = -width.toFloat()
                        onRemove()
                    }
                    else -> {
                        androidx.compose.animation.core.animate(from, 0f,
                            animationSpec = androidx.compose.animation.core.spring(dampingRatio = 0.8f, stiffness = 700f)) { x, _ -> pull = x }
                        pull = 0f
                    }
                }
            },
        )) {
        Box(Modifier.matchParentSize()) {
            if (pull > 0f) NextBack(armed = pull >= nextAt, afterLast = afterLast) else if (pull < 0f) RemoveBack()
        }
        Box(Modifier.offset { androidx.compose.ui.unit.IntOffset(shown(pull).toInt(), 0) }
            .background(MaterialTheme.colorScheme.background, RoundedCornerShape(16.dp))) { content() }
    }
}

/** What a swipe left uncovers: the row going. */
@Composable
fun RemoveBack() {
    Box(Modifier.fillMaxSize().clip(RoundedCornerShape(16.dp))
        .background(MaterialTheme.colorScheme.errorContainer.copy(alpha = 0.6f)).padding(end = 22.dp),
        contentAlignment = Alignment.CenterEnd) {
        Icon(Icons.Rounded.Delete, "Remove", tint = MaterialTheme.colorScheme.onErrorContainer)
    }
}

/** Where a swipe right puts a song: after the last one added (the default), or next. */
const val SWIPE_RIGHT = "swipe_right"

/** Whether a swipe right puts songs after the last one added, as set. */
@Composable
fun swipeAfterLast(): Boolean =
    LocalStore.current.prefs.liveChoice(SWIPE_RIGHT, "after_last").collectAsState().value == "after_last"

/** A swipe right: [tracks] after the last one added, or next, as set; [what] said so. */
fun swipeAdd(store: dance.duckduck.wetowl.Store, tracks: List<Track>, what: String) {
    if (store.prefs.liveChoice(SWIPE_RIGHT, "after_last").value == "after_last") {
        store.playback.addAfterLast(tracks)
        store.playback.notes.tryEmit("Added after the last: $what")
    } else {
        store.playback.add(tracks, next = true)
        store.playback.notes.tryEmit("Playing next: $what")
    }
}

/** What a swipe right uncovers: the song going on next (or after the last one added),
 *  its icon lit once letting go will do it. */
@Composable
fun NextBack(armed: Boolean = false, afterLast: Boolean = false) {
    val scheme = MaterialTheme.colorScheme
    Box(Modifier.fillMaxSize().clip(RoundedCornerShape(16.dp))
        .background(if (armed) scheme.primary else scheme.primaryContainer)
        .padding(start = 22.dp), contentAlignment = Alignment.CenterStart) {
        Icon(if (afterLast) Icons.Rounded.LowPriority else Icons.Rounded.SkipNext,
            if (afterLast) "Add after last" else "Play next",
            tint = if (armed) scheme.onPrimary else scheme.onPrimaryContainer)
    }
}

/**
 * A song drawn as a tile rather than a row: a tap does what the tile is for, a long press
 * opens the same menu every song row has.
 */
@Composable
fun SongTile(t: Track?, onClick: () -> Unit, modifier: Modifier = Modifier, content: @Composable () -> Unit) {
    var menu by remember { mutableStateOf(false) }
    val haptics = androidx.compose.ui.platform.LocalHapticFeedback.current
    // Not clipped: a rounded clip round the whole tile shaved the first letters off its last line.
    Box(modifier.combinedClickable(onClick = onClick, onLongClick = if (t == null) null else ({
        haptics.performHapticFeedback(androidx.compose.ui.hapticfeedback.HapticFeedbackType.LongPress)
        menu = true
    }))) { content() }
    if (menu && t != null) SongSheet(t, onDismiss = { menu = false })
}
