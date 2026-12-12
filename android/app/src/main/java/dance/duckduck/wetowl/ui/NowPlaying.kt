package dance.duckduck.wetowl.ui

import kotlinx.coroutines.delay
import androidx.compose.foundation.gestures.awaitFirstDown
import androidx.compose.foundation.gestures.awaitEachGesture
import androidx.compose.foundation.basicMarquee
import androidx.compose.animation.core.animateFloat
import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.gestures.detectHorizontalDragGestures
import androidx.compose.foundation.gestures.detectTapGestures
import androidx.compose.foundation.gestures.detectVerticalDragGestures
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.interaction.collectIsPressedAsState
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
import androidx.compose.material.icons.automirrored.rounded.VolumeOff
import androidx.compose.material.icons.automirrored.rounded.VolumeUp
import androidx.compose.material.icons.rounded.Bedtime
import androidx.compose.material.icons.rounded.Devices
import androidx.compose.material.icons.rounded.Download
import androidx.compose.material.icons.rounded.DownloadDone
import androidx.compose.material.icons.rounded.Downloading
import androidx.compose.material.icons.rounded.Draw
import androidx.compose.material.icons.rounded.Favorite
import androidx.compose.material.icons.rounded.FavoriteBorder
import androidx.compose.material.icons.rounded.KeyboardArrowDown
import androidx.compose.material.icons.rounded.LibraryAdd
import androidx.compose.material.icons.rounded.Lyrics
import androidx.compose.material.icons.rounded.MoreHoriz
import androidx.compose.material.icons.rounded.Pause
import androidx.compose.material.icons.rounded.PlayArrow
import androidx.compose.material.icons.rounded.Repeat
import androidx.compose.material.icons.rounded.RepeatOne
import androidx.compose.material.icons.rounded.Shuffle
import androidx.compose.material.icons.rounded.SkipNext
import androidx.compose.material.icons.rounded.SkipPrevious
import androidx.compose.material.icons.rounded.Timer
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Slider
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableFloatStateOf
import androidx.compose.runtime.mutableStateMapOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.scale
import androidx.compose.ui.geometry.CornerRadius
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.drawscope.drawIntoCanvas
import androidx.compose.ui.graphics.lerp
import androidx.compose.ui.graphics.nativeCanvas
import androidx.compose.ui.graphics.toArgb
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import dance.duckduck.wetowl.core.RepeatMode
import dance.duckduck.wetowl.core.Track
import dance.duckduck.wetowl.core.peaks
import dance.duckduck.wetowl.ui.theme.Wave
import dance.duckduck.wetowl.ui.theme.colourEdge
import kotlin.math.max
import kotlin.math.min

/** The wash's settings: how colourful (0 grey, 1 the cover's own, 2 twice it) and how bright (0 none, 1 full). */
const val WASH_COLOUR = "np_wash_colour"
const val WASH_BRIGHT = "np_wash_bright"
const val WASH_COLOUR_DEFAULT = 1.3f
const val WASH_BRIGHT_DEFAULT = 0.35f

/**
 * The cover's colour washed down Now playing from the top: [colour] scales its chroma (in
 * OKLab, so the hue holds as it grows or fades), [bright] how much of it shows over [ground].
 * It runs a good way down before it is gone, rather than a band along the top.
 */
internal fun washBrush(ground: Color, cover: Color, colour: Float, bright: Float): Brush {
    val ok = cover.convert(androidx.compose.ui.graphics.colorspace.ColorSpaces.Oklab)
    val tinted = Color(ok.red, ok.green * colour, ok.blue * colour, 1f,
        androidx.compose.ui.graphics.colorspace.ColorSpaces.Oklab)
        .convert(androidx.compose.ui.graphics.colorspace.ColorSpaces.Srgb)
    val amount = bright.coerceIn(0f, 1f) * 0.8f
    return Brush.verticalGradient(0f to lerp(ground, tinted, amount), 0.45f to lerp(ground, tinted, amount * 0.4f),
        0.85f to ground, 1f to ground)
}

/** The song, whole: the record on its deck, its name, and the panel that plays it. */
@Composable
fun NowPlayingScreen(onClose: () -> Unit, onQueue: () -> Unit, bottom: Dp? = null) {
    val store = LocalStore.current
    val go = LocalGo.current
    val now by store.playback.now.collectAsState()
    val raw = now.track
    if (raw == null) { onClose(); return }
    val t = store.edited(raw)
    // Read where it is drawn, not here: the screen is not composed again four times a second.
    val progress = rememberProgress()
    val scheme = MaterialTheme.colorScheme
    // The cover's own colour washed down from the top, as colourful and as bright as the
    // settings say; faded over to the next song's at the theme's own pace, not swapped.
    val washColour by store.prefs.liveNumber(WASH_COLOUR, WASH_COLOUR_DEFAULT).collectAsState()
    val washBright by store.prefs.liveNumber(WASH_BRIGHT, WASH_BRIGHT_DEFAULT).collectAsState()
    val wash by androidx.compose.animation.animateColorAsState(parseHex(t.coverColor) ?: scheme.primary,
        androidx.compose.animation.core.tween(1300, easing = androidx.compose.animation.core.CubicBezierEasing(0.37f, 0f, 0.63f, 1f)),
        label = "wash")
    var drag by remember { mutableFloatStateOf(0f) }
    var words by remember { mutableStateOf(false) }
    var sleeve by remember { mutableStateOf(false) }
    var devicesOpen by remember { mutableStateOf(false) }

    Box(
        Modifier.fillMaxSize()
            .background(washBrush(scheme.background, wash, washColour, washBright))
            .pointerInput(Unit) {
                detectVerticalDragGestures(onDragEnd = { if (drag > 160) onClose(); drag = 0f }) { _, dy -> drag += dy }
            },
    ) {
        Column(Modifier.fillMaxSize().statusBarsPadding()
            .then(if (bottom != null) Modifier.padding(bottom = bottom) else Modifier.navigationBarsPadding())
            // The tab bar's own inset: the panel's edges stand right over the bar's.
            .padding(horizontal = 12.dp),
            horizontalAlignment = Alignment.CenterHorizontally) {
            // The way out, the queue it is playing from (and the way into it), where it plays.
            // Each part turns to a new cover's colour in its own moment, from the top down.
            Wave { wave -> Row(wave.fillMaxWidth().padding(top = 4.dp), verticalAlignment = Alignment.CenterVertically) {
                IconButton(onClick = onClose) { Icon(Icons.Rounded.KeyboardArrowDown, "Close", Modifier.size(30.dp)) }
                Text(now.queue?.name ?: "Now playing", style = MaterialTheme.typography.titleMedium, maxLines = 1,
                    overflow = TextOverflow.Ellipsis, textAlign = TextAlign.Center,
                    modifier = Modifier.weight(1f).clip(RoundedCornerShape(10.dp)).clickable(onClick = onQueue).padding(6.dp))
                if (sleeve) IconButton(onClick = { sleeve = false }) {
                    Icon(Icons.Rounded.Draw, "Turn the sleeve back", tint = MaterialTheme.colorScheme.primary)
                }
                IconButton(onClick = { devicesOpen = true }) { Icon(Icons.Rounded.Devices, "Where it plays") }
            } }
            when {
                sleeve -> BoxWithConstraints(Modifier.weight(1f).fillMaxWidth(), contentAlignment = Alignment.Center) {
                    SleeveBack(t.id, minOf(maxWidth, maxHeight - 64.dp))
                }
                words -> LyricsNow(t, Modifier.weight(1f).padding(horizontal = 12.dp))
                else -> BoxWithConstraints(Modifier.weight(1f).fillMaxWidth(), contentAlignment = Alignment.BottomCenter) {
                    val side = minOf(maxWidth * 0.62f, maxHeight / (SHELF_HEADROOM + 1 + REFLECTION))
                    CoverShelf(now.queue?.items.orEmpty().map { store.edited(it) }, now.row, side,
                        // The very record swiped to: not "previous", which restarts a song some
                        // seconds in, nor "next", which skips songs not here yet.
                        onJump = store.playback::jumpTo,
                        onTap = {}, playing = now.playing,
                        groove = { progress.value })
                }
            }
            Wave { wave -> Box(wave, contentAlignment = Alignment.Center) { Credits(t, onClose) } }
            Spacer(Modifier.height(12.dp))
            Wave { wave ->
                Box(wave, contentAlignment = Alignment.Center) {
                    PlayerPanel(t, words, onWords = { words = !words; sleeve = false },
                        onSleeve = { sleeve = true; words = false })
                }
            }
            Spacer(Modifier.height(8.dp))
        }
    }
    if (devicesOpen) DevicesSheet { devicesOpen = false }
}

/** The song's name, who it is by and what it is on, each a way to them. */
@Composable
private fun Credits(t: Track, onClose: () -> Unit) {
    val go = LocalGo.current
    val scheme = MaterialTheme.colorScheme
    Column(Modifier.fillMaxWidth(), horizontalAlignment = Alignment.CenterHorizontally) {
        Text(t.name, maxLines = 1, textAlign = TextAlign.Center,
            style = MaterialTheme.typography.headlineSmall, color = scheme.onSurface,
            modifier = Modifier.basicMarquee(iterations = Int.MAX_VALUE, initialDelayMillis = 1500, velocity = 36.dp))
        // Each name its own link: a song by several goes to whichever is tapped.
        Row(Modifier.basicMarquee(iterations = Int.MAX_VALUE, initialDelayMillis = 1500, velocity = 36.dp),
            verticalAlignment = Alignment.CenterVertically) {
            val names = t.artists.ifEmpty { listOf(t.artistLine) }
            names.forEachIndexed { i, a ->
                Text(a, maxLines = 1, style = MaterialTheme.typography.titleMedium, color = scheme.primary,
                    modifier = Modifier.clip(RoundedCornerShape(6.dp))
                        .clickable(enabled = t.artists.isNotEmpty()) { go.artist(a); onClose() }.padding(horizontal = 4.dp))
                if (i < names.lastIndex) Text(",", style = MaterialTheme.typography.titleMedium, color = scheme.primary.copy(alpha = 0.7f))
            }
        }
        t.album?.takeIf { it.isNotBlank() }?.let { album ->
            Text(album, maxLines = 1, textAlign = TextAlign.Center,
                style = MaterialTheme.typography.bodyMedium,
                color = scheme.onSurfaceVariant,
                modifier = Modifier.basicMarquee(iterations = Int.MAX_VALUE, initialDelayMillis = 1500, velocity = 36.dp)
                    .clip(RoundedCornerShape(6.dp))
                    .clickable { go.album(album, t.artists.firstOrNull()); onClose() }.padding(horizontal = 4.dp))
        }
    }
}

/**
 * The panel, laid out as the Flutter player's: the song's own buttons across the top
 * (repeat and shuffle at the far end), the bar with its times at either end, then the
 * transport large across the bottom between the volume and the sleep timer.
 */
@Composable
private fun PlayerPanel(t: Track, words: Boolean, onWords: () -> Unit, onSleeve: () -> Unit) {
    val store = LocalStore.current
    val now by store.playback.now.collectAsState()
    val favs by store.favourites.collectAsState()
    val onPhone by store.offline.onPhone.collectAsState()
    val keeping by store.offline.keeping.collectAsState()
    val sleep by store.playback.sleep.collectAsState()
    val scheme = MaterialTheme.colorScheme
    var adding by remember { mutableStateOf(false) }
    var menu by remember { mutableStateOf(false) }
    var sleeping by remember { mutableStateOf(false) }
    var volume by remember { mutableStateOf(false) }
    val icon = 26.dp

    Column(Modifier.fillMaxWidth().clip(RoundedCornerShape(30.dp))
        .background(Brush.verticalGradient(listOf(scheme.surfaceContainerHighest.copy(alpha = 0.85f),
            scheme.surfaceContainer.copy(alpha = 0.92f))))
        .border(1.5.dp, Brush.verticalGradient(listOf(Color.White.copy(alpha = 0.22f), Color.White.copy(alpha = 0.04f))),
            RoundedCornerShape(30.dp))
        .padding(horizontal = 10.dp, vertical = 12.dp)) {
        Row(Modifier.fillMaxWidth(), verticalAlignment = Alignment.CenterVertically) {
            val fav = t.id in favs
            IconButton(onClick = { store.launch { store.setFavourite(t, !fav) } }) {
                Icon(if (fav) Icons.Rounded.Favorite else Icons.Rounded.FavoriteBorder,
                    if (fav) "Remove from favourites" else "Add to favourites",
                    tint = if (fav) scheme.primary else scheme.onSurface, modifier = Modifier.size(icon))
            }
            IconButton(onClick = onWords) {
                Icon(Icons.Rounded.Lyrics, if (words) "Show the record" else "Words",
                    tint = if (words) scheme.primary else scheme.onSurface, modifier = Modifier.size(icon))
            }
            IconButton(onClick = { adding = true }) { Icon(Icons.Rounded.LibraryAdd, "Add to playlist", Modifier.size(icon)) }
            val key = "track:${t.id}"
            val here = t.id in onPhone
            val coming = t.id in keeping
            IconButton(onClick = {
                when {
                    store.offline.isKept(key) -> store.offline.forget(key)
                    here -> store.playback.notes.tryEmit("Kept with a list on this phone")
                    else -> store.offline.keep(key, t.name, listOf(t))
                }
            }) {
                Icon(when { here -> Icons.Rounded.DownloadDone; coming -> Icons.Rounded.Downloading; else -> Icons.Rounded.Download },
                    when { here -> "Kept on this phone"; coming -> "Being kept…"; else -> "Keep on this phone" },
                    tint = if (here) scheme.primary else scheme.onSurface, modifier = Modifier.size(icon))
            }
            IconButton(onClick = { menu = true }) { Icon(Icons.Rounded.MoreHoriz, "More", Modifier.size(icon)) }
            Spacer(Modifier.weight(1f))
            val repeat = now.queue?.repeat ?: RepeatMode.OFF
            IconButton(onClick = store.playback::cycleRepeat) {
                Icon(if (repeat == RepeatMode.ONE) Icons.Rounded.RepeatOne else Icons.Rounded.Repeat,
                    when (repeat) { RepeatMode.OFF -> "Repeat off"; RepeatMode.ALL -> "Repeat queue"; RepeatMode.ONE -> "Repeat song" },
                    tint = if (repeat != RepeatMode.OFF) scheme.primary else scheme.onSurface, modifier = Modifier.size(icon))
            }
            IconButton(onClick = store.playback::shuffle) { Icon(Icons.Rounded.Shuffle, "Shuffle what is coming", Modifier.size(icon)) }
        }

        PositionRow(t, now.buffering, now.playing)

        Row(Modifier.fillMaxWidth().padding(vertical = 4.dp), horizontalArrangement = Arrangement.SpaceEvenly,
            verticalAlignment = Alignment.CenterVertically) {
            IconButton(onClick = { volume = true }) { Icon(Icons.AutoMirrored.Rounded.VolumeUp, "Volume", Modifier.size(26.dp)) }
            IconButton(onClick = store.playback::previous, modifier = Modifier.size(56.dp)) {
                Icon(Icons.Rounded.SkipPrevious, "Previous", Modifier.size(44.dp))
            }
            // Round, the accent's own, with the glass's lit edge in its own colour.
            Box(Modifier.size(64.dp).clip(androidx.compose.foundation.shape.CircleShape).background(scheme.primary)
                .colourEdge(scheme.primary, androidx.compose.foundation.shape.CircleShape)
                .clickable(onClick = store.playback::toggle), contentAlignment = Alignment.Center) {
                Icon(if (now.playing) Icons.Rounded.Pause else Icons.Rounded.PlayArrow, if (now.playing) "Pause" else "Play",
                    tint = scheme.onPrimary, modifier = Modifier.size(36.dp))
            }
            IconButton(onClick = store.playback::next, modifier = Modifier.size(56.dp)) {
                Icon(Icons.Rounded.SkipNext, "Next", Modifier.size(44.dp))
            }
            IconButton(onClick = { sleeping = true }) {
                Icon(if (sleep != null) Icons.Rounded.Bedtime else Icons.Rounded.Timer, sleepLabel(sleep),
                    tint = if (sleep != null) scheme.primary else scheme.onSurface, modifier = Modifier.size(26.dp))
            }
        }
    }
    // The song as it was when the button was pressed: the next one starting while the
    // picker or the menu is open must not change what they act on.
    val addingFor = remember(adding) { t }
    val menuFor = remember(menu) { t }
    if (adding) AddToPlaylistDialog(listOf(addingFor)) { adding = false }
    if (menu) SongSheet(menuFor, onDismiss = { menu = false }, extra = listOf(
        SheetAction(Icons.Rounded.Draw, "Draw on the sleeve") { onSleeve() }))
    if (sleeping) SleepDialog { sleeping = false }
    if (volume) VolumeDialog { volume = false }
}

/** The phone's music volume, here rather than on the side of the phone. */
@Composable
private fun VolumeDialog(onDone: () -> Unit) {
    val context = androidx.compose.ui.platform.LocalContext.current
    val audio = remember { context.getSystemService(android.media.AudioManager::class.java) }
    val top = audio.getStreamMaxVolume(android.media.AudioManager.STREAM_MUSIC).coerceAtLeast(1)
    var v by remember { mutableFloatStateOf(audio.getStreamVolume(android.media.AudioManager.STREAM_MUSIC).toFloat() / top) }
    val store = LocalStore.current
    val go = LocalGo.current
    val eq by store.eq.state.collectAsState()
    AlertDialog(onDismissRequest = onDone, title = { Text("Volume") },
        text = {
            Column {
                Row(verticalAlignment = Alignment.CenterVertically) {
                    Icon(if (v == 0f) Icons.AutoMirrored.Rounded.VolumeOff else Icons.AutoMirrored.Rounded.VolumeUp, null)
                    Slider(v, { nv ->
                        v = nv
                        audio.setStreamVolume(android.media.AudioManager.STREAM_MUSIC, Math.round(nv * top), 0)
                    }, Modifier.padding(start = 12.dp))
                }
                // The tone, briefly: on or off, a preset, the bass. The full set is a tap away.
                if (eq.available) {
                    Row(Modifier.fillMaxWidth().padding(top = 8.dp), verticalAlignment = Alignment.CenterVertically) {
                        Text("Equalizer", style = MaterialTheme.typography.titleSmall, modifier = Modifier.weight(1f))
                        androidx.compose.material3.Switch(eq.on, store.eq::setOn)
                    }
                    if (eq.on) {
                        androidx.compose.foundation.lazy.LazyRow(horizontalArrangement = Arrangement.spacedBy(6.dp),
                            modifier = Modifier.padding(vertical = 4.dp)) {
                            item {
                                androidx.compose.material3.FilterChip(eq.preset < 0 && eq.bands.all { it.level == 0 },
                                    onClick = store.eq::flat, label = { Text("Flat") })
                            }
                            items(eq.presets.size) { i ->
                                androidx.compose.material3.FilterChip(eq.preset == i, onClick = { store.eq.usePreset(i) },
                                    label = { Text(eq.presets[i]) })
                            }
                        }
                        Row(verticalAlignment = Alignment.CenterVertically) {
                            Text("Bass", style = MaterialTheme.typography.bodyMedium, modifier = Modifier.width(48.dp))
                            Slider(eq.bass / 1000f, { store.eq.setBass((it * 1000).toInt()) })
                        }
                        TextButton(onClick = { onDone(); go.open("equalizer") }) { Text("Every band…") }
                    }
                }
            }
        },
        confirmButton = { TextButton(onClick = onDone) { Text("Done") } })
}

// ----------------------------------------------------------------------- the bar

private val shapes = mutableStateMapOf<Int, List<Int>?>()

/**
 * Where the song is, drawn as its shape: a bar for each slice of it, as loud as that
 * slice is, the part played in the accent and a knob riding the edge. Flat until the
 * shape arrives, and for a song whose audio is not here yet. Tap or drag to go there.
 */
@Composable
fun WaveBar(trackId: Int, value: Float, loading: Boolean, modifier: Modifier = Modifier, playing: Boolean = false,
            onSeek: (Float) -> Unit, onDone: () -> Unit) {
    val store = LocalStore.current
    LaunchedEffect(trackId) {
        if (!shapes.containsKey(trackId)) shapes[trackId] = runCatching { store.api.peaks(trackId) }.getOrNull()
    }
    val look by store.prefs.liveChoice("np_seekbar", "wave").collectAsState()
    val peaks = shapes[trackId]
    // The squiggle's wave travels while the music plays and flattens out when it stops.
    // Paused (flat, once it has settled), in Battery Saver or with animations off it does not
    // run at all: a wave nobody can see move was still a redraw every frame.
    val still = rememberStillness()
    val waving = playing && look == "squiggle" && !still
    val swell by animateFloatAsState(if (waving) 1f else 0f, androidx.compose.animation.core.tween(400), label = "swell")
    val phase = if (look == "squiggle" && (waving || swell > 0f)) androidx.compose.animation.core.rememberInfiniteTransition(label = "squiggle")
        .animateFloat(0f, (2 * Math.PI).toFloat(), androidx.compose.animation.core.infiniteRepeatable(
            // Slow: a wave a little over three seconds long, under the music rather than racing it.
            androidx.compose.animation.core.tween(3400, easing = androidx.compose.animation.core.LinearEasing)), label = "phase")
        else null
    val rise by animateFloatAsState(if (peaks != null) 1f else 0f, label = "rise")
    val ink = MaterialTheme.colorScheme.primary
    val rest = MaterialTheme.colorScheme.onSurfaceVariant.copy(alpha = 0.45f)
    // The newest of each, whenever the bar is touched: kept from the first time, they sought
    // with a song length from when the screen opened.
    val seekTo by androidx.compose.runtime.rememberUpdatedState(onSeek)
    val letGo by androidx.compose.runtime.rememberUpdatedState(onDone)
    Canvas(modifier.height(24.dp)
        // A touch anywhere on the bar goes there at once and follows the finger, in any
        // direction, until it lifts: nothing else on the page gets to take the drag.
        .pointerInput(Unit) {
            awaitEachGesture {
                val down = awaitFirstDown(requireUnconsumed = false)
                down.consume()
                seekTo((down.position.x / size.width).coerceIn(0f, 1f))
                while (true) {
                    val event = awaitPointerEvent()
                    val c = event.changes.firstOrNull { it.id == down.id } ?: break
                    if (!c.pressed) { c.consume(); break }
                    c.consume()
                    seekTo((c.position.x / size.width).coerceIn(0f, 1f))
                }
                letGo()
            }
        }) {
        val mid = size.height / 2
        val edge = value * size.width
        if (look == "squiggle") {
            // Material You's squiggle: the part played a travelling wave, the rest a flat line.
            val amp = 3.dp.toPx() * swell
            val length = 26.dp.toPx()
            val shift = phase?.value ?: 0f
            val thick = 3.5.dp.toPx()
            // Started half a line in, so its rounded end is drawn whole rather than cut by the edge;
            // and the wave grows in over its first length and eases out before the knob, so both
            // ends lie still on the middle line while the wave travels between them.
            val start = thick / 2
            val end = edge - 3.dp.toPx()
            if (end > start) {
                val wave = androidx.compose.ui.graphics.Path()
                var x = start
                wave.moveTo(start, mid)
                while (x < end) {
                    x = (x + 2f).coerceAtMost(end)
                    val inFrom = ((x - start) / length).coerceIn(0f, 1f)
                    val outTo = ((end - x) / (length / 2)).coerceIn(0f, 1f)
                    val taper = inFrom * inFrom * (3 - 2 * inFrom) * (outTo * outTo * (3 - 2 * outTo))
                    wave.lineTo(x, mid + amp * taper * kotlin.math.sin(2 * Math.PI.toFloat() * x / length - shift))
                }
                drawPath(wave, ink, style = androidx.compose.ui.graphics.drawscope.Stroke(thick,
                    cap = androidx.compose.ui.graphics.StrokeCap.Round, join = androidx.compose.ui.graphics.StrokeJoin.Round))
            }
            if (edge + 8.dp.toPx() < size.width) drawLine(rest, Offset(edge + 8.dp.toPx(), mid), Offset(size.width, mid),
                strokeWidth = 3.5.dp.toPx(), cap = androidx.compose.ui.graphics.StrokeCap.Round)
            drawRoundRect(ink, Offset(edge - 2.dp.toPx(), mid - 9.dp.toPx()), androidx.compose.ui.geometry.Size(4.dp.toPx(), 18.dp.toPx()),
                CornerRadius(2.dp.toPx()))
            return@Canvas
        }
        if (look == "solid") {
            val h = 6.dp.toPx()
            drawRoundRect(rest, Offset(0f, mid - h / 2), androidx.compose.ui.geometry.Size(size.width, h), CornerRadius(h / 2))
            drawRoundRect(ink, Offset(0f, mid - h / 2), androidx.compose.ui.geometry.Size(edge.coerceAtLeast(h), h), CornerRadius(h / 2))
            drawCircle(ink, 8.dp.toPx(), Offset(edge.coerceIn(8.dp.toPx(), size.width - 8.dp.toPx()), mid))
            return@Canvas
        }
        val bar = 2.dp.toPx()
        val gap = 1.5.dp.toPx()
        val count = max(1, ((size.width + gap) / (bar + gap)).toInt())
        val left = ((size.width - (count * (bar + gap) - gap)) / 2)
        val flat = min(1.dp.toPx(), mid)
        for (i in 0 until count) {
            var h = flat
            if (!peaks.isNullOrEmpty()) {
                val from = i * peaks.size / count
                val to = max(from + 1, ((i + 1) * peaks.size + count - 1) / count)
                var top = 0
                for (k in from until min(to, peaks.size)) top = max(top, peaks[k])
                val full = (top / 255f * mid).coerceIn(flat, mid)
                h = flat + (full - flat) * rise
            }
            val x = left + i * (bar + gap)
            drawRoundRect(if (x + bar / 2 <= edge) ink else rest, Offset(x, mid - h),
                androidx.compose.ui.geometry.Size(bar, h * 2), CornerRadius(bar / 2))
        }
        drawCircle(ink, 6.dp.toPx(), Offset(edge.coerceIn(6.dp.toPx(), size.width - 6.dp.toPx()), mid))
    }
}

/** The words, following the song: only this is composed again as it moves. */
@Composable
private fun LyricsNow(t: Track, modifier: Modifier) {
    val (pos, _) = rememberPosition()
    LyricsPane(t, pos, modifier)
}

/** The time gone, the bar, the length: the part of the panel that moves with the song, on its own. */
@Composable
private fun PositionRow(t: Track, buffering: Boolean, playing: Boolean) {
    val store = LocalStore.current
    val scheme = MaterialTheme.colorScheme
    val (pos, dur) = rememberPosition()
    // Under the finger while it is down; after letting go, where it was let go, until the
    // player has caught up — so the bar never jumps back to where the song was.
    var seeking by remember { mutableStateOf<Float?>(null) }
    var landing by remember { mutableStateOf<Float?>(null) }
    val actual = if (dur > 0) pos.toFloat() / dur else 0f
    // Let go of the spot only once the position this bar draws has caught up with it. It is
    // read a few times a second; asking the player directly said "there" before the drawn
    // value had moved, and for a moment the bar went back to where the song had been.
    val drawn by rememberUpdatedState(actual)
    LaunchedEffect(landing) {
        val target = landing ?: return@LaunchedEffect
        kotlinx.coroutines.withTimeoutOrNull(2500) {
            while (kotlin.math.abs(drawn - target) > 0.012f) delay(40)
        }
        landing = null
    }
    val shown = seeking ?: landing ?: actual
    Row(Modifier.fillMaxWidth().padding(horizontal = 6.dp), verticalAlignment = Alignment.CenterVertically) {
        Text(formatTime((shown * dur).toLong()).ifEmpty { "0:00" }, style = MaterialTheme.typography.titleSmall,
            color = scheme.onSurface, modifier = Modifier.width(48.dp))
        WaveBar(t.id, shown.coerceIn(0f, 1f), loading = buffering, playing = playing, modifier = Modifier.weight(1f),
            onSeek = { seeking = it },
            onDone = {
                seeking?.let { f ->
                    // The length asked of the player now, not remembered from when the screen opened.
                    val length = store.playback.durationMs
                    if (length > 0) { store.playback.seek((f * length).toLong()); landing = f }
                }
                seeking = null
            })
        Text(if (dur > 0) formatTime(dur) else "", style = MaterialTheme.typography.titleSmall, color = scheme.onSurface,
            textAlign = TextAlign.End, modifier = Modifier.width(48.dp))
    }
}
