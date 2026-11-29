package dance.duckduck.wetowl.ui

import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.setValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.mutableFloatStateOf
import androidx.compose.foundation.layout.Spacer
import androidx.compose.runtime.collectAsState
import androidx.compose.animation.core.Animatable
import androidx.compose.animation.core.spring
import androidx.compose.animation.core.Spring
import androidx.compose.foundation.gestures.detectHorizontalDragGestures
import androidx.compose.foundation.gestures.detectTapGestures
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.wrapContentHeight
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.snapshotFlow
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clipToBounds
import androidx.compose.ui.draw.drawWithContent
import androidx.compose.ui.graphics.BlendMode
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.CompositingStrategy
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.compose.ui.zIndex
import dance.duckduck.wetowl.core.Track
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.launch
import kotlinx.coroutines.withTimeoutOrNull
import kotlin.math.abs

/** How much of a cover's height its reflection takes, under it. */
const val REFLECTION = 0.24f

// Square, as a record sleeve is: rounded off, the art looks like an app icon of itself.
private const val CORNER = 2

/** The record on the deck, as a share of the cover's side. */
const val PLATTER = 0.92f

/** How much of the record shows above the cover: enough that its label is in the open. */
private const val PEEK = 0.45f

/** The room over the cover the record leans up into, as a share of the cover's side. */
const val SHELF_HEADROOM = PLATTER * PEEK

/** How far apart two places on the shelf are, as a share of the cover's side. */
private const val STEP = 0.67f

/**
 * The record playing, and the ones either side of it on a shelf: the one before to the
 * left, the one after to the right, smaller and turned away. Each stands on a faint
 * reflection of itself. Dragging sideways moves along the shelf, and letting go past
 * halfway plays the record that has come to the middle.
 */
@Composable
fun CoverShelf(
    items: List<Track>,
    row: Int,
    side: Dp,
    /** Play this row of the queue: the record a swipe brought to the middle, exactly that one. */
    onJump: (Int) -> Unit,
    onTap: () -> Unit,
    modifier: Modifier = Modifier,
    press: Float = 1f,
    /** The record turns, and the arm is down on it, while this is true. */
    playing: Boolean = false,
    /** How far through the side the song is, 0 to 1: where the needle is. */
    groove: () -> Float = { 0f },
) {
    val store = LocalStore.current
    val density = LocalDensity.current
    val stepPx = with(density) { side.toPx() } * STEP
    // Where the shelf is looking, as a place in the queue: 3.0 is the fourth record in the
    // middle, 3.5 halfway to the fifth. Every cover stands at its own place minus this, so
    // there is one number to get right and nothing can disagree with it for a frame — the
    // song changing, the drag, the settling all move the same thing.
    var view by remember { mutableFloatStateOf(row.toFloat()) }
    var held by remember { mutableStateOf(false) }
    var discOut by remember { mutableStateOf(true) }
    var settling by remember { mutableStateOf<kotlinx.coroutines.Job?>(null) }
    val scope = rememberCoroutineScope()
    val count by rememberUpdatedState(items.size)
    val current by rememberUpdatedState(row)
    val jump by rememberUpdatedState(onJump)
    // The song changed some other way (a button, the queue, another device): glide there.
    LaunchedEffect(row) {
        if (held) return@LaunchedEffect
        settling?.cancel()
        androidx.compose.animation.core.animate(view, row.toFloat(),
            animationSpec = spring(dampingRatio = 0.85f, stiffness = Spring.StiffnessMediumLow)) { v, _ -> view = v }
    }

    Box(
        modifier.fillMaxWidth().height(side * (SHELF_HEADROOM + 1 + REFLECTION))
            .pointerInput(Unit) {
                detectHorizontalDragGestures(
                    onDragStart = { held = true; settling?.cancel() },
                    onDragEnd = {
                        held = false
                        // Past a third of the way to the next place: that one. One place a swipe.
                        val from = current
                        val off = view - from
                        val target = when {
                            off > 0.3f -> from + 1
                            off < -0.3f -> from - 1
                            else -> from
                        }.coerceIn(0, (count - 1).coerceAtLeast(0))
                        if (target != from) jump(target)
                        settling = scope.launch {
                            androidx.compose.animation.core.animate(view, target.toFloat(),
                                animationSpec = spring(dampingRatio = 0.85f, stiffness = Spring.StiffnessMediumLow)) { v, _ -> view = v }
                            // The player did not move to it (the house said no, say): back to the song playing.
                            if (target != from && withTimeoutOrNull(2000) { snapshotFlow { current }.first { it == target } } == null) {
                                androidx.compose.animation.core.animate(view, current.toFloat(), animationSpec = spring()) { v, _ -> view = v }
                            }
                        }
                    },
                    onDragCancel = {
                        held = false
                        settling = scope.launch {
                            androidx.compose.animation.core.animate(view, current.toFloat(), animationSpec = spring()) { v, _ -> view = v }
                        }
                    },
                ) { change, dx ->
                    change.consume()
                    view = (view - dx / stepPx).coerceIn(-0.15f, (count - 1) + 0.15f)
                }
            }
            // A tap puts the record back in its sleeve, or takes it out again, as on Flutter's stage.
            .pointerInput(Unit) { detectTapGestures { discOut = !discOut; onTap() } },
        contentAlignment = Alignment.TopCenter,
    ) {
        // The record playing, behind its cover and leaning up out of it, with the arm on it.
        // It stays where it is while the covers move along the shelf in front of it.
        val record by store.prefs.liveFlag("np_record", true).collectAsState()
        val neighbours by store.prefs.liveFlag("np_neighbours", true).collectAsState()
        val reflections by store.prefs.liveFlag("np_reflections", true).collectAsState()
        if (record) items.getOrNull(row)?.let { t -> Deck(t, side, playing, groove, inSleeve = !discOut) }
        val centre = kotlin.math.round(view).toInt()
        for (i in centre - 2..centre + 2) {
            val t = items.getOrNull(i) ?: continue
            val place = i - view
            if (!neighbours && abs(place) > 0.98f) continue
            if (abs(place) > 2.2f) continue
            // Each cover keeps its own state by its song, so a cover is the same thing before
            // and after the song changes, and follows the shelf on its own spring: the further
            // out, the softer, so they trail one after another.
            androidx.compose.runtime.key(t.rowKey) {
                Sleeve(t, side, place, if (i == row) press else 1f, stepPx, reflections)
            }
        }
    }
}

@Composable
private fun Sleeve(t: Track, side: Dp, target: Float, press: Float, stepPx: Float, reflection: Boolean = true) {
    val p by androidx.compose.animation.core.animateFloatAsState(target, spring(
        dampingRatio = 0.9f,
        stiffness = when {
            abs(target) < 0.6f -> 1400f
            abs(target) < 1.4f -> 520f
            else -> 300f
        }), label = "place")
    val away = abs(p)
    val scale = (1f - 0.42f * away.coerceAtMost(1.6f)).coerceIn(0.24f, 1f) * press
    val along = stepPx * p * (1f - 0.08f * away)
    // Turned away from the middle, the way a record on a shelf is.
    val turn = 44.7f * p.coerceIn(-1.4f, 1.4f)
    // Only the record arriving at the edge fades; the near neighbours are solid.
    val fade = if (away <= 1f) 1f else (2f - away).coerceIn(0f, 1f)
    Column(
        Modifier.zIndex(-away).padding(top = side * SHELF_HEADROOM).graphicsLayer {
            translationX = along
            scaleX = scale; scaleY = scale
            rotationY = turn
            cameraDistance = 14f * density
            alpha = fade
        },
        horizontalAlignment = Alignment.CenterHorizontally,
    ) {
        TrackArt(t, side, corner = CORNER.dp, small = false)
        if (reflection) Reflection(t, side) else Spacer(Modifier.height(side * REFLECTION))
    }
}

/** The inch of light a cover picks up from what it stands on: its own bottom, upside down, fading out. */
@Composable
private fun Reflection(t: Track, side: Dp) {
    Box(
        Modifier.size(side, side * REFLECTION).clipToBounds()
            .graphicsLayer { compositingStrategy = CompositingStrategy.Offscreen }
            .drawWithContent {
                drawContent()
                drawRect(Brush.verticalGradient(0f to Color.Black.copy(alpha = 0.32f), 1f to Color.Transparent),
                    blendMode = BlendMode.DstIn)
            },
        contentAlignment = Alignment.TopCenter,
    ) {
        Box(Modifier.wrapContentHeight(Alignment.Top, unbounded = true).graphicsLayer { scaleY = -1f }) {
            TrackArt(t, side, corner = CORNER.dp, small = false)
        }
    }
}

/**
 * The record on the deck, as Flutter's stage has it. It comes up out of its sleeve —
 * rising from the middle of the cover, growing to full size, settling with a touch of
 * bounce — and goes back in when it is put away. A new song: the old record goes back
 * into its sleeve first, then the new one comes out of its own. The arm is only there
 * once the record is nearly out, comes down onto it as it settles, and lifts off and
 * swings back when the music stops.
 */
@Composable
private fun Deck(t: Track, side: Dp, playing: Boolean, groove: () -> Float, inSleeve: Boolean) {
    val platter = side * PLATTER
    val out = remember { androidx.compose.animation.core.Animatable(1f) }
    val arm = remember { androidx.compose.animation.core.Animatable(if (playing) 1f else 0f) }
    var shown by remember { mutableStateOf(t) }
    LaunchedEffect(t.rowKey, inSleeve) {
        if (shown.rowKey != t.rowKey) {
            if (out.value > 0f) out.animateTo(0f, androidx.compose.animation.core.tween((400 * out.value).toInt().coerceAtLeast(1),
                easing = androidx.compose.animation.core.LinearEasing))
            shown = t
        }
        if (inSleeve) out.animateTo(0f, androidx.compose.animation.core.tween(400, easing = androidx.compose.animation.core.LinearEasing))
        else out.animateTo(1f, androidx.compose.animation.core.tween(1050, easing = androidx.compose.animation.core.LinearEasing))
    }
    LaunchedEffect(playing) {
        arm.animateTo(if (playing) 1f else 0f, androidx.compose.animation.core.tween(if (playing) 760 else 620,
            easing = androidx.compose.animation.core.FastOutSlowInEasing))
    }
    val u = out.value
    val density = LocalDensity.current
    // Where the record is between the sleeve (its middle at the cover's middle, a little
    // smaller than the cover) and the deck (above it, full size).
    val deckY = with(density) { (platter / 2).toPx() }
    val sleeveY = with(density) { (side * SHELF_HEADROOM + side / 2).toPx() }
    val up = 1f - (1f - u) * (1f - u) * (1f - u)
    val grow = (1f - kotlin.math.cos(Math.PI.toFloat() * u)) / 2f
    val back = 1.70158f
    val bounce = 1f + (back + 1f) * (u - 1f) * (u - 1f) * (u - 1f) + back * (u - 1f) * (u - 1f)
    val rise = (1f - bounce) * with(density) { platter.toPx() } * 0.03f
    val small = (side.value * 0.94f / platter.value).coerceIn(0.2f, 1f)
    val scale = small + (1f - small) * grow
    val dy = (sleeveY + (deckY - sleeveY) * up) - deckY - rise
    // The arm and the light on the record: only once it is nearly on the deck.
    val placed = ((u - 0.82f) / 0.18f).coerceIn(0f, 1f)
    Box(Modifier.zIndex(-5f)) {
        Box(Modifier.graphicsLayer { translationY = dy; scaleX = scale; scaleY = scale }) {
            SpinningDisc(shown, platter, playing)
            if (placed > 0f) RecordLight(platter, Modifier.graphicsLayer { alpha = placed })
        }
        if (placed > 0f) Tonearm(platter, kotlin.math.min(lowering(u), arm.value), groove,
            Modifier.graphicsLayer { alpha = placed })
    }
}
