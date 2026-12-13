package dance.duckduck.wetowl.ui

import kotlinx.coroutines.launch
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.layout.onSizeChanged
import dance.duckduck.wetowl.ui.theme.glassEdge
import dance.duckduck.wetowl.ui.theme.*
import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.gestures.detectHorizontalDragGestures
import androidx.compose.foundation.gestures.detectTapGestures
import androidx.compose.foundation.gestures.detectVerticalDragGestures
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.navigationBarsPadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.statusBarsPadding
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.rounded.QueueMusic
import androidx.compose.material.icons.rounded.Favorite
import androidx.compose.material.icons.rounded.FavoriteBorder
import androidx.compose.material.icons.rounded.KeyboardArrowDown
import androidx.compose.material.icons.rounded.MoreVert
import androidx.compose.material.icons.rounded.Pause
import androidx.compose.material.icons.rounded.PlayArrow
import androidx.compose.material.icons.rounded.Repeat
import androidx.compose.material.icons.rounded.RepeatOne
import androidx.compose.material.icons.rounded.Shuffle
import androidx.compose.material.icons.rounded.Lyrics
import androidx.compose.material.icons.rounded.Devices
import androidx.compose.material.icons.rounded.Draw
import androidx.compose.material3.LocalContentColor
import androidx.compose.material.icons.rounded.Bedtime
import androidx.compose.material.icons.rounded.SkipNext
import androidx.compose.material.icons.rounded.SkipPrevious
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.LinearProgressIndicator
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableFloatStateOf
import androidx.compose.runtime.mutableLongStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.lerp
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import dance.duckduck.wetowl.core.RepeatMode
import dance.duckduck.wetowl.ui.theme.Kicker
import kotlinx.coroutines.delay

/**
 * How far through the song, 0 to 1, as a state to read where it is drawn: reading it in a
 * draw block repaints that one thing as the song moves, and nothing else.
 */
@Composable
fun rememberProgress(): androidx.compose.runtime.State<Float> {
    val playback = LocalStore.current.playback
    val progress = remember { androidx.compose.runtime.mutableFloatStateOf(0f) }
    LaunchedEffect(Unit) {
        while (true) {
            val d = playback.durationMs
            progress.floatValue = if (d > 0) (playback.positionMs.toFloat() / d).coerceIn(0f, 1f) else 0f
            delay(250)
        }
    }
    return progress
}

/** Where the song is, read off the player a few times a second while it is on screen. */
@Composable
fun rememberPosition(): Pair<Long, Long> {
    val playback = LocalStore.current.playback
    var pos by remember { mutableLongStateOf(playback.positionMs) }
    var dur by remember { mutableLongStateOf(playback.durationMs) }
    // Four times a second while the music plays and the screen is in front. Paused, the
    // position does not move, so once a second is plenty (a seek from the lock screen still
    // shows within it); behind, not at all — this loop kept waking the phone four times a
    // second from the background for as long as music played with the player open.
    val inFront = rememberInFront()
    LaunchedEffect(Unit) {
        while (true) {
            inFront()
            pos = playback.positionMs
            dur = playback.durationMs
            delay(if (playback.exo.isPlaying) 250 else 1000)
        }
    }
    return pos to dur
}

/**
 * Where the song is: a groove pressed into the ground, the part played filled with the
 * accent, and a small moulded knob riding it. Drag or tap anywhere along it.
 */
@Composable
fun SeekBar(value: Float, onSeek: (Float) -> Unit, onDone: () -> Unit, modifier: Modifier = Modifier) {
    val accent = MaterialTheme.colorScheme.primary
    BoxWithConstraints(
        modifier.fillMaxWidth().height(30.dp)
            .pointerInput(Unit) {
                detectTapGestures { onSeek((it.x / size.width).coerceIn(0f, 1f)); onDone() }
            }
            .pointerInput(Unit) {
                detectHorizontalDragGestures(onDragEnd = onDone, onDragCancel = onDone) { change, _ ->
                    onSeek((change.position.x / size.width).coerceIn(0f, 1f))
                }
            },
        contentAlignment = Alignment.CenterStart,
    ) {
        val w = maxWidth
        Box(Modifier.fillMaxWidth().height(6.dp).well(corner = 3.dp))
        Box(Modifier.width(w * value).height(6.dp).clip(RoundedCornerShape(3.dp)).background(accent))
        Box(Modifier.padding(start = ((w - 18.dp) * value).coerceAtLeast(0.dp)).size(18.dp)
            .clip(androidx.compose.foundation.shape.CircleShape).background(accent))
    }
}

/** The bar over the tabs: what is playing, its progress, play/pause. Tap to open. */
@Composable
fun MiniPlayer(onOpen: () -> Unit, modifier: Modifier = Modifier) {
    val store = LocalStore.current
    val now by store.playback.now.collectAsState()
    val t = now.track ?: return
    // Read in the line's own drawing: the bar is not composed again as the song moves.
    val progress = rememberProgress()
    // Swiped sideways, the song and its cover go with the finger: far enough to the left the
    // next song comes in from the right, to the right the one before from the left.
    val scope = androidx.compose.runtime.rememberCoroutineScope()
    val slide = remember { androidx.compose.animation.core.Animatable(0f) }
    var width by remember { androidx.compose.runtime.mutableIntStateOf(1) }
    val haptics = androidx.compose.ui.platform.LocalHapticFeedback.current
    fun settle(v: Float) = scope.launch {
        val x = slide.value
        val far = width * 0.28f
        val way = when { x < -far || (v < -1200f && x < 0) -> 1; x > far || (v > 1200f && x > 0) -> -1; else -> 0 }
        if (way == 0) {
            slide.animateTo(0f, androidx.compose.animation.core.spring(dampingRatio = 0.75f, stiffness = 600f))
            return@launch
        }
        haptics.performHapticFeedback(androidx.compose.ui.hapticfeedback.HapticFeedbackType.LongPress)
        slide.animateTo(-way * width.toFloat(), androidx.compose.animation.core.tween(150))
        if (way > 0) store.playback.next() else store.playback.previous()
        slide.snapTo(way * width * 0.5f)
        slide.animateTo(0f, androidx.compose.animation.core.spring(dampingRatio = 0.8f, stiffness = 450f))
    }
    // The finger is followed on a box that stays put, the box drawn moves under it: measured
    // on the moving one, each step would be taken from where the last one left it.
    Box(
        modifier.fillMaxWidth().padding(horizontal = 12.dp).height(68.dp)
            .onSizeChanged { width = it.width.coerceAtLeast(1) }
            .pointerInput(Unit) { detectVerticalDragGestures { _, dy -> if (dy < -12) onOpen() } }
            .pointerInput(Unit) {
                val tracker = androidx.compose.ui.input.pointer.util.VelocityTracker()
                detectHorizontalDragGestures(
                    onDragStart = { tracker.resetTracking() },
                    onDragEnd = { settle(tracker.calculateVelocity().x) },
                    onDragCancel = { settle(0f) },
                ) { change, dx ->
                    change.consume()
                    tracker.addPosition(change.uptimeMillis, change.position)
                    scope.launch { slide.snapTo(slide.value + dx) }
                }
            },
    ) {
    // The whole box goes with the finger: its glass, its edge, the line along the bottom.
    Box(
        Modifier.matchParentSize()
            .graphicsLayer {
                translationX = slide.value
                alpha = 1f - (kotlin.math.abs(slide.value) / width * 1.2f).coerceIn(0f, 0.8f)
            }
            .tonal(corner = 22.dp)
            .clip(RoundedCornerShape(22.dp))
            .clickable(onClick = onOpen),
    ) {
        Row(Modifier.fillMaxSize().padding(start = 10.dp, end = 8.dp), verticalAlignment = Alignment.CenterVertically) {
            Row(Modifier.weight(1f), verticalAlignment = Alignment.CenterVertically) {
            TrackArt(t, 48.dp, corner = 12.dp)
            Spacer(Modifier.width(12.dp))
            Column(Modifier.weight(1f)) {
                Text(store.edited(t).name, style = MaterialTheme.typography.titleSmall, maxLines = 1, overflow = TextOverflow.Ellipsis)
                Text(t.artistLine, style = MaterialTheme.typography.bodySmall, maxLines = 1, overflow = TextOverflow.Ellipsis,
                    color = MaterialTheme.colorScheme.onSurfaceVariant)
            }
            }
            IconButton(onClick = store.playback::toggle) {
                Icon(if (now.playing) Icons.Rounded.Pause else Icons.Rounded.PlayArrow,
                    if (now.playing) "Pause" else "Play", tint = MaterialTheme.colorScheme.primary,
                    modifier = Modifier.size(30.dp))
            }
            IconButton(onClick = store.playback::next) { Icon(Icons.Rounded.SkipNext, "Next") }
        }
        // Where the song is: drawn on the box's own lit edge, as thin as it, along the bottom
        // and up round both bottom corners, fading in from where each corner meets its side.
        val ink = MaterialTheme.colorScheme.primary
        val edgePath = remember { androidx.compose.ui.graphics.Path() }
        val part = remember { androidx.compose.ui.graphics.Path() }
        val measure = remember { androidx.compose.ui.graphics.PathMeasure() }
        androidx.compose.foundation.Canvas(Modifier.matchParentSize()) {
            val stroke = 1.5.dp.toPx()
            val r = 22.dp.toPx()
            val inset = stroke / 2
            val ri = r - inset
            val w = size.width
            val h = size.height
            edgePath.reset()
            edgePath.moveTo(inset, h - r)
            edgePath.arcTo(androidx.compose.ui.geometry.Rect(androidx.compose.ui.geometry.Offset(r, h - r), ri), 180f, -90f, false)
            edgePath.lineTo(w - r, h - inset)
            edgePath.arcTo(androidx.compose.ui.geometry.Rect(androidx.compose.ui.geometry.Offset(w - r, h - r), ri), 90f, -90f, false)
            val style = androidx.compose.ui.graphics.drawscope.Stroke(stroke, cap = androidx.compose.ui.graphics.StrokeCap.Round)
            // Nothing where a corner starts, the full colour by the time it reaches the bottom.
            val fade = androidx.compose.ui.graphics.Brush.verticalGradient(
                0f to ink.copy(alpha = 0f), 1f to ink, startY = h - r, endY = h - r * 0.25f)
            measure.setPath(edgePath, false)
            val done = measure.length * progress.value
            if (done > 0f) {
                part.reset()
                measure.getSegment(0f, done, part, true)
                drawPath(part, fade, style = style)
            }
        }
    }
    }
}

internal fun sleepLabel(at: Long?): String = when {
    at == null -> "Sleep timer"
    at < 0 -> "Stops after this song"
    else -> "Stops in ${((at - System.currentTimeMillis()) / 60_000 + 1)} min"
}

/** The phone's own equalizer, pointed at this player. */
fun openEqualizer(context: android.content.Context, session: Int) {
    val i = android.content.Intent(android.media.audiofx.AudioEffect.ACTION_DISPLAY_AUDIO_EFFECT_CONTROL_PANEL)
        .putExtra(android.media.audiofx.AudioEffect.EXTRA_AUDIO_SESSION, session)
        .putExtra(android.media.audiofx.AudioEffect.EXTRA_PACKAGE_NAME, context.packageName)
        .putExtra(android.media.audiofx.AudioEffect.EXTRA_CONTENT_TYPE, android.media.audiofx.AudioEffect.CONTENT_TYPE_MUSIC)
    runCatching { context.startActivity(i) }.onFailure {
        android.widget.Toast.makeText(context, "This phone has no equalizer to open", android.widget.Toast.LENGTH_SHORT).show()
    }
}
