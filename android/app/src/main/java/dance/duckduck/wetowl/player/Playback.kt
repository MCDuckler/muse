package dance.duckduck.wetowl.player

import android.content.Context
import android.net.Uri
import android.os.Bundle
import android.os.SystemClock
import androidx.media3.common.AudioAttributes
import androidx.media3.common.C
import androidx.media3.common.MediaItem
import androidx.media3.common.MediaMetadata
import androidx.media3.common.PlaybackException
import androidx.media3.common.Player
import androidx.media3.datasource.okhttp.OkHttpDataSource
import androidx.media3.exoplayer.ExoPlayer
import androidx.media3.exoplayer.source.DefaultMediaSourceFactory
import dance.duckduck.wetowl.core.Api
import dance.duckduck.wetowl.core.ApiError
import dance.duckduck.wetowl.core.QueueState
import dance.duckduck.wetowl.core.RepeatMode
import dance.duckduck.wetowl.core.Track
import dance.duckduck.wetowl.core.promote
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.MutableSharedFlow
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.isActive
import kotlinx.coroutines.launch
import kotlinx.coroutines.sync.Mutex
import kotlinx.coroutines.sync.withLock
import kotlin.math.pow

/** What the screens draw from: the queue, the row playing, and whether it is. */
data class NowPlaying(
    val queue: QueueState? = null,
    /** The row of [QueueState.items] playing. */
    val row: Int = -1,
    val playing: Boolean = false,
    val buffering: Boolean = false,
    val error: String? = null,
) {
    val track: Track? get() = queue?.items?.getOrNull(row)
}

/**
 * The music. One ExoPlayer for the process, holding the songs of the queue that can be
 * played; the house holds the queue itself.
 *
 * Every change goes to the house first and its answer is what the list becomes, laid
 * onto the player by [reconcile] — which never touches the item playing, so moving,
 * adding and removing rows around a song never interrupts it. The notification and
 * the lock screen drive the same ExoPlayer, and what they do comes back here through
 * its listener: the cursor is written, the listen is counted.
 */
class Playback(
    context: Context,
    private val api: Api,
    dataSource: androidx.media3.datasource.DataSource.Factory = OkHttpDataSource.Factory(api.http),
    /** Whether a song is whole among the songs kept on the phone (Offline.hasWhole). */
    private val isKept: (Int) -> Boolean = { true },
    /** Whether a song streamed now should be the house's lighter copy (saverNow). */
    private val saverNow: () -> Boolean = { false },
    /** Whether a song is kept on the phone in full (see Offline.onPhone). */
    private val onPhone: (Int) -> Boolean = { false },
    private val onQueueSaved: (Int) -> Unit,
) {
    private val scope = CoroutineScope(SupervisorJob() + Dispatchers.Main.immediate +
        kotlinx.coroutines.CoroutineExceptionHandler { _, e ->
            note("FAILED ${e.javaClass.simpleName}: ${e.message}\n" + e.stackTraceToString().lines().take(12).joinToString("\n"))
        })
    private val ops = Mutex()

    val exo: ExoPlayer = ExoPlayer.Builder(context)
        .setMediaSourceFactory(DefaultMediaSourceFactory(dataSource))
        .setAudioAttributes(
            AudioAttributes.Builder().setUsage(C.USAGE_MEDIA).setContentType(C.AUDIO_CONTENT_TYPE_MUSIC).build(),
            /* handleAudioFocus = */ true)
        .setHandleAudioBecomingNoisy(true)
        .setWakeMode(C.WAKE_MODE_NETWORK)
        .build()

    /** What the player did, newest last: kept to look at, and to send when something goes wrong. */
    val log = MutableStateFlow<List<String>>(emptyList())
    private val clock = java.text.SimpleDateFormat("HH:mm:ss.SSS", java.util.Locale.ROOT)
    fun note(line: String) {
        val l = log.value
        log.value = (if (l.size >= 400) l.drop(l.size - 399) else l) + "${clock.format(java.util.Date())}  $line"
    }

    private val _now = MutableStateFlow(NowPlaying())
    val now: StateFlow<NowPlaying> = _now

    /** Something to say about a change that went wrong, for a snackbar. */
    val notes = MutableSharedFlow<String>(extraBufferCapacity = 4)

    private var listenStartedAt = 0L
    private var listenTrack: Int? = null
    private var listenMs = 0L
    private var saver: Job? = null

    init {
        exo.addListener(object : Player.Listener {
            override fun onMediaItemTransition(item: MediaItem?, reason: Int) {
                holdAtEnd()
                wakeFor(item)
                note("song → ${item?.mediaMetadata?.title} (${item?.mediaId}) reason=$reason")
                closeListen(completed = reason == Player.MEDIA_ITEM_TRANSITION_REASON_AUTO)
                val row = rowOf(item)
                val before = lastRow
                lastRow = row
                // On by itself past a song still on its way (the player only holds the
                // ones that are here): back to that one, held for until it lands.
                if (reason == Player.MEDIA_ITEM_TRANSITION_REASON_AUTO && waiting == null) {
                    val q = _now.value.queue
                    val skipped = if (q != null && before >= 0 && row > before + 1)
                        (before + 1 until row).firstOrNull { r -> q.items.getOrNull(r)?.let { !here(it) && !it.isFailed } == true }
                    else null
                    if (q != null && skipped != null) {
                        note("held for ${q.items[skipped].name}: still on its way")
                        scope.launch { ops.withLock { _now.value.queue?.let { reconcile(it, startRow = skipped, autoplay = true) } } }
                    }
                }
                lookAhead()
                publish(row = row)
                openListen()
                applyGain()
                if (reason != Player.MEDIA_ITEM_TRANSITION_REASON_PLAYLIST_CHANGED) saveCursor()
                topUp()
            }

            override fun onPlayWhenReadyChanged(playWhenReady: Boolean, reason: Int) {
                // Stopped at the end of the song it was asked to stop after: done with.
                if (reason == Player.PLAY_WHEN_READY_CHANGE_REASON_END_OF_MEDIA_ITEM && stopAfterKey.value != null) {
                    note("stopped after ${exo.currentMediaItem?.mediaMetadata?.title}, as asked")
                    stopAfterKey.value = null
                    holdAtEnd()
                    // On to the next one, waiting, so play starts it rather than the end of this.
                    if (exo.hasNextMediaItem()) exo.seekToNextMediaItem()
                }
            }

            override fun onIsPlayingChanged(isPlaying: Boolean) {
                note(if (isPlaying) "playing at ${exo.currentPosition} ms" else "stopped at ${exo.currentPosition} ms (state ${exo.playbackState}, wanted ${exo.playWhenReady})")
                if (isPlaying) openListen() else pauseListen()
                publish()
                if (!isPlaying) saveCursor()
            }

            override fun onPositionDiscontinuity(old: Player.PositionInfo, new: Player.PositionInfo, reason: Int) {
                if (reason == Player.DISCONTINUITY_REASON_SEEK) changed.tryEmit(Unit)
            }

            override fun onPlaybackStateChanged(state: Int) {
                note("state ${when (state) { Player.STATE_IDLE -> "idle"; Player.STATE_BUFFERING -> "buffering"; Player.STATE_READY -> "ready"; else -> "ended" }}")
                publish()
                if (state == Player.STATE_ENDED) closeListen(completed = true)
            }

            override fun onPlayerError(error: PlaybackException) {
                note("ERROR ${error.errorCodeName}: ${error.message} ${error.cause?.message ?: ""}")
                _now.value = _now.value.copy(error = error.errorCodeName)
                // On to the next one — playing only if the music was on. A song that will
                // not load while paused is said, and waits there; it never starts the music.
                // In someone else's jam the host keeps time: a song that fails here is not
                // a reason for this phone to go on without the room.
                val wanted = exo.playWhenReady && remote == null
                if (wanted) notes.tryEmit("Could not play ${_now.value.track?.name ?: "that"} — skipping")
                if (wanted && exo.hasNextMediaItem()) {
                    exo.seekToNextMediaItem()
                    exo.prepare()
                    exo.play()
                }
            }
        })
        // The position, every thirty seconds while playing, so another device — or this
        // one after a restart — picks up where it was. Thirty, not fifteen: each one is a
        // request and a radio wake-up, and a pause or a skip writes it at once.
        saver = scope.launch {
            while (isActive) {
                delay(30_000)
                if (exo.isPlaying) saveCursor()
            }
        }
    }

    // ------------------------------------------------------------------ reading
    val positionMs: Long get() = exo.currentPosition.coerceAtLeast(0)

    /**
     * The Wi-Fi lock only for a song that comes over the network. WAKE_MODE_NETWORK holds
     * one for as long as anything plays, so a song kept on the phone, or one this phone's
     * door fetched to a file, kept the radio up for nothing. A wake lock is still held
     * either way: the CPU has to keep decoding with the screen off.
     */
    private var wakeMode = C.WAKE_MODE_NETWORK
    private fun wakeFor(item: MediaItem?) {
        val id = item?.mediaMetadata?.extras?.getInt("track_id", -1) ?: -1
        val local = item?.localConfiguration?.uri?.scheme == "file" || (id >= 0 && onPhone(id))
        val mode = if (local) C.WAKE_MODE_LOCAL else C.WAKE_MODE_NETWORK
        if (mode == wakeMode) return
        wakeMode = mode
        exo.setWakeMode(mode)
    }
    val durationMs: Long get() = exo.duration.takeIf { it != C.TIME_UNSET } ?: (_now.value.track?.durationMs ?: 0)

    private fun rowOf(item: MediaItem?): Int {
        val q = _now.value.queue ?: return -1
        val id = item?.mediaId ?: return -1
        return q.items.indexOfFirst { it.rowKey == id }
    }

    private fun publish(queue: QueueState? = _now.value.queue, row: Int? = null) {
        val held = waiting?.let { k -> queue?.items?.indexOfFirst { it.rowKey == k }?.takeIf { it >= 0 } }
        val r = row ?: held ?: rowOf(exo.currentMediaItem).takeIf { it >= 0 } ?: _now.value.row
        _now.value = NowPlaying(
            queue = queue,
            row = r,
            playing = exo.isPlaying || (exo.playWhenReady && exo.playbackState == Player.STATE_BUFFERING),
            buffering = held != null || exo.playbackState == Player.STATE_BUFFERING,
        )
        changed.tryEmit(Unit)
    }

    /** Something another device would want to know changed: playing, the song, a seek. */
    val changed = MutableSharedFlow<Unit>(extraBufferCapacity = 1, onBufferOverflow = kotlinx.coroutines.channels.BufferOverflow.DROP_OLDEST)

    // ------------------------------------------------------------------ the list
    @androidx.annotation.VisibleForTesting
    internal fun itemFor(t: Track): MediaItem {
        val meta = MediaMetadata.Builder()
            .setTitle(t.name)
            .setArtist(t.artistLine)
            .setAlbumTitle(t.album)
            .setArtworkUri(api.coverUrl(t, small = false)?.let(Uri::parse))
            .setIsPlayable(true)
            .setIsBrowsable(false)
            .setExtras(Bundle().apply { putInt("track_id", t.id) })
            .build()
        val file = local[t.id]
        val b = MediaItem.Builder().setMediaId(t.rowKey).setMediaMetadata(meta)
        when {
            file != null -> b.setUri(file)
            // Kept on the phone: from there, under the key it was kept with, as always.
            isKept(t.id) -> b.setUri(api.streamUrl(t)).setCustomCacheKey(cacheKey(t.id))
            // Streamed: the lighter copy on a data plan, and kept as it plays (Offline).
            else -> {
                val saver = saverNow()
                b.setUri(api.streamUrl(t, saver))
                streamKey(t, saver)?.let(b::setCustomCacheKey)
            }
        }
        return b.build()
    }

    // ------------------------------------------------------------------ songs on their way
    /** The row the player was last on: what an automatic move to the next one passed over. */
    private var lastRow = -1

    private var askedAhead: List<Int> = emptyList()
    private var askedAheadAt = 0L

    /**
     * The songs about to play that are not here yet, asked for now, in playing order.
     * The house fetches them first — through this phone's own door when it is open,
     * rather than waiting for a computer at home to be switched on.
     */
    private fun lookAhead() {
        val q = _now.value.queue?.takeIf { it.id > 0 } ?: return
        val from = (waiting?.let { k -> q.items.indexOfFirst { it.rowKey == k } }?.takeIf { it >= 0 }
            ?: _now.value.row).coerceAtLeast(0)
        val ids = q.items.drop(from).take(8).filter { !here(it) && !it.isFailed }.map { it.id }.distinct()
        if (ids.isEmpty()) return
        val now = SystemClock.elapsedRealtime()
        // The same few again only after a while: the house is already on them.
        if (ids == askedAhead && now - askedAheadAt < 60_000) return
        askedAhead = ids; askedAheadAt = now
        scope.launch { runCatching { api.promote(ids) }.onFailure { note("asking ahead: ${it.message}") } }
    }

    /** Songs this phone fetched itself (the door), by track: a file to play from. */
    private val local = java.util.concurrent.ConcurrentHashMap<Int, String>()

    /** Playable here: the house has it, or this phone does. */
    private fun here(t: Track) = t.isReady || local.containsKey(t.id)

    /**
     * The row asked for whose song is still on its way. The player holds for it rather
     * than skipping past to the next one that is here, and starts it when it lands.
     */
    private var waiting: String? = null
    private var waitingJob: Job? = null

    private fun stopWaiting() {
        waiting = null
        waitingJob?.cancel(); waitingJob = null
    }

    /** A song fetched on this phone has landed: played from here at once if it is the one held for. */
    fun localArrived(id: Int, file: java.io.File) {
        local[id] = Uri.fromFile(file).toString()
        scope.launch {
            ops.withLock {
                val q = _now.value.queue ?: return@withLock
                if (q.items.any { it.id == id }) reconcile(q)
            }
        }
    }

    /**
     * Lay [q] onto the player. The playable rows become its items; the song playing
     * stays exactly where it is (the items around it are swapped out from under it) when
     * it is still in the queue. [startRow] / [autoplay] are for putting a queue on.
     */
    private fun reconcile(q: QueueState, startRow: Int? = null, startMs: Long = 0, autoplay: Boolean? = null) {
        val held = waiting
        if (held != null && startRow == null) {
            val row = q.items.indexOfFirst { it.rowKey == held }
            val t = q.items.getOrNull(row)
            when {
                // Here now: put on from that row, playing.
                t != null && here(t) -> { stopWaiting(); return reconcile(q, startRow = row, autoplay = true) }
                // Still coming: the list is taken, the player keeps holding.
                t != null && !t.isFailed -> {
                    _now.value = _now.value.copy(queue = q)
                    publish(queue = q)
                    return
                }
                // Gone or failed: on with what is here.
                else -> { stopWaiting(); exo.play() }
            }
        }
        if (startRow != null) stopWaiting()
        val playable = q.items.filter(::here)
        val current = exo.currentMediaItem?.mediaId
        val keepAt = if (startRow == null && current != null) playable.indexOfFirst { it.rowKey == current } else -1
        _now.value = _now.value.copy(queue = q)
        if (keepAt >= 0) {
            val at = exo.currentMediaItemIndex
            if (at + 1 < exo.mediaItemCount) exo.removeMediaItems(at + 1, exo.mediaItemCount)
            if (at > 0) exo.removeMediaItems(0, at)
            val before = playable.subList(0, keepAt).map(::itemFor)
            val after = playable.subList(keepAt + 1, playable.size).map(::itemFor)
            if (before.isNotEmpty()) exo.addMediaItems(0, before)
            if (after.isNotEmpty()) exo.addMediaItems(after)
        } else {
            val want = (startRow ?: q.cursorRow).coerceIn(0, (q.items.size - 1).coerceAtLeast(0))
            // The first playable row at or after the one asked for.
            val startKey = q.items.drop(want).firstOrNull(::here)?.rowKey
            val index = playable.indexOfFirst { it.rowKey == startKey }.coerceAtLeast(0)
            val wasPlaying = exo.isPlaying
            val play = autoplay ?: wasPlaying
            val asked = q.items.getOrNull(want)
            exo.setMediaItems(playable.map(::itemFor), index, if (startRow == null) startMs else 0)
            exo.prepare()
            if (play && asked != null && !here(asked) && !asked.isFailed) {
                // The song asked for is on its way (the house, or this phone's door, is
                // fetching it): held for, not skipped. If it never comes, on with the next.
                exo.pause()
                waiting = asked.rowKey
                waitingJob?.cancel()
                waitingJob = scope.launch {
                    delay(90_000)
                    if (waiting == asked.rowKey) { stopWaiting(); exo.play(); publish(); lastRow = _now.value.row }
                }
            } else if (play) exo.play()
        }
        exo.repeatMode = when (q.repeat) {
            RepeatMode.OFF -> Player.REPEAT_MODE_OFF
            RepeatMode.ALL -> Player.REPEAT_MODE_ALL
            RepeatMode.ONE -> Player.REPEAT_MODE_ONE
        }
        publish(queue = q)
        applyGain()
        lastRow = _now.value.row
        lookAhead()
    }

    /**
     * Moves already drawn but not yet answered. While there are any, an answer (or a
     * refresh) describes a list older than the one on screen: laying it down would snap
     * rows back and forth. Only the answer to the last one is taken.
     */
    private val unanswered = java.util.concurrent.atomic.AtomicInteger()

    /** Run a change against the house, one at a time, and take its answer. */
    private fun change(what: String, drawn: Boolean = false, op: suspend () -> QueueState?) {
        if (isLocal) {
            if (drawn) unanswered.decrementAndGet()
            notes.tryEmit("Playing from the phone: the queue changes again once the house is back"); return
        }
        scope.launch {
            ops.withLock {
                try {
                    val q = op()?.let { sameSlice(it) }
                    val left = if (drawn) unanswered.decrementAndGet() else unanswered.get()
                    if (q != null && left <= 0) reconcile(q)
                } catch (e: ApiError) {
                    if (drawn) unanswered.decrementAndGet()
                    notes.tryEmit("$what: ${e.message}")
                    refresh()
                }
            }
        }
    }

    /**
     * A long queue's answer is the slice around the house's own cursor, which need not be
     * the slice on screen: taken as it was, the whole list moved under the finger right
     * after a drop. The slice that was showing is asked for instead.
     */
    private suspend fun sameSlice(a: QueueState): QueueState {
        val cur = _now.value.queue ?: return a
        if (!a.isWindowed || cur.id != a.id || a.windowFrom == cur.windowFrom) return a
        return runCatching { api.queue(a.id, around = cur.windowFrom + cur.items.size / 2) }.getOrDefault(a)
    }

    // ------------------------------------------------------------------ putting music on
    /** Put a queue on, from its own place or from [row]. */
    suspend fun open(id: Int, row: Int? = null, autoplay: Boolean = true) {
        ops.withLock {
            val q = api.queue(id)
            onQueueSaved(id)
            reconcile(q, startRow = row, startMs = if (row == null) q.positionMs else 0, autoplay = autoplay)
            if (q.items.any { !here(it) }) prioritise(id)
        }
    }

    /**
     * [tracks] from [start], into the queue named [name] (made if there is none; the
     * same list played twice lands in the same place rather than leaving a trail).
     */
    suspend fun playList(tracks: List<Track>, start: Int, name: String, queues: List<QueueState>) {
        if (tracks.isEmpty()) return
        ops.withLock {
            val id = queues.firstOrNull { it.name == name && it.sharedFrom == null }?.id
                ?: api.createQueue(name).id
            val q = api.replaceQueue(id, tracks.map { it.id }, cursor = start)
            onQueueSaved(id)
            reconcile(q, startRow = start, autoplay = true)
            if (tracks.any { !here(it) }) prioritise(id)
        }
    }

    /** Handed the music by another device: this queue, at this song, this far in. */
    suspend fun take(queueId: Int, trackId: Int?, positionMs: Long) {
        ops.withLock {
            val q = api.queue(queueId)
            onQueueSaved(queueId)
            val row = q.items.indexOfFirst { it.id == trackId }.takeIf { it >= 0 } ?: q.cursorRow
            reconcile(q, startRow = row, autoplay = true)
            if (positionMs > 0) exo.seekTo(positionMs)
        }
    }

    /** Its songs fetched by the house before anything else waiting — outside the lock:
     *  it changes nothing about the queue, and the next change should not wait on it. */
    private fun prioritise(id: Int) {
        scope.launch { runCatching { api.prioritise(id) } }
    }

    fun playNext(t: Track) = add(listOf(t), next = true)
    fun addToEnd(t: Track) = add(listOf(t), next = false)

    fun addAfterLast(t: Track) = addAfterLast(listOf(t))

    /**
     * The row last added or moved by hand in each queue, by its row id (which no insert
     * or move changes): where "after last" puts the next ones in that queue. Each queue
     * keeps its own, and keeps it when the app is closed.
     */
    private val lastPlaced = context.getSharedPreferences("after_last", Context.MODE_PRIVATE)

    private fun placed(queueId: Int, itemId: Int?) {
        if (itemId != null) lastPlaced.edit().putInt("q$queueId", itemId).apply()
    }

    private fun lastPlacedIn(queueId: Int): Int? = lastPlaced.getInt("q$queueId", -1).takeIf { it >= 0 }

    /**
     * "Play next" is straight after the song playing here, always — not after earlier
     * play-nexts (the house's own "next" walks past those), and not after the row the
     * house last heard was playing, which can be a song or two behind the phone.
     */
    fun add(tracks: List<Track>, next: Boolean) {
        if (next) return addAfter(tracks, origin = "next") { playingRow() }
        val id = _now.value.queue?.id ?: return notes.tryEmit("Put something on first").let { }
        change("Adding") {
            val a = api.addToQueue(id, tracks.map { it.id }, next = false)
            placed(id, added(a, tracks.size).lastOrNull())
            a
        }
    }

    /** The row playing here, by its row id. */
    private fun playingRow(): Int? = _now.value.track?.itemId

    /**
     * Below the song last added or moved, the way a run of them is built up one after
     * another; straight after the song playing when there is none yet, or when that one
     * has already played.
     */
    fun addAfterLast(tracks: List<Track>) = addAfter(tracks, origin = null) { a ->
        // Read here, in turn: an add still on its way is the last one placed.
        afterLastIn(a)
    }

    /** The row "after last" goes after in [a]: the one last placed there, while it is
     *  still to come; else the song playing. Never [except] (the row being moved). */
    private fun afterLastIn(a: QueueState, except: Int? = null): Int? {
        val anchor = lastPlacedIn(a.id)?.takeIf { it != except }
        val at = a.items.indexOfFirst { it.itemId == anchor }
        val playing = a.items.indexOfFirst { it.itemId == playingRow() }
        // Already behind the song playing: what goes after it would never be heard. Not in
        // the slice held here at all (kept from long ago, the queue moved on): where it is
        // cannot be told, so after the song playing rather than perhaps into the past.
        val behind = at < 0 || at < (if (playing >= 0) playing else a.cursorIndex - a.windowFrom)
        return anchor?.takeUnless { behind } ?: playingRow()
    }

    /** A row already in this queue, moved below the song last added or moved — the
     *  queue's own swipe, when swipes go "after last". */
    fun moveAfterLast(row: Int) {
        val q = _now.value.queue ?: return
        val item = q.items.getOrNull(row)?.itemId ?: return
        if (item == playingRow()) return
        change("Moving") {
            val a = _now.value.queue ?: q
            val after = afterLastIn(a, except = item)
            val b = try { api.arrangeQueue(a.id, listOf(item), after) }
                catch (e: ApiError) { if (after == null) throw e else api.arrangeQueue(a.id, listOf(item), null) }
            placed(a.id, item)
            b
        }
    }

    /** Added at the end, then laid down by row id straight after the row [after] names
     *  (the house's own playing row when it names none). */
    private fun addAfter(tracks: List<Track>, origin: String?, after: (QueueState) -> Int?) {
        if (tracks.isEmpty()) return
        val q = _now.value.queue ?: return notes.tryEmit("Put something on first").let { }
        change("Adding") {
            val a = api.addToQueue(q.id, tracks.map { it.id }, next = false, origin = origin)
            val fresh = added(a, tracks.size)
            if (fresh.isEmpty()) return@change a
            val at = after(a)
            val b = try {
                api.arrangeQueue(q.id, fresh, at)
            } catch (e: ApiError) {
                // That row is gone from the queue since: after the song playing instead.
                if (at == null) throw e
                api.arrangeQueue(q.id, fresh, null)
            }
            placed(q.id, fresh.last())
            b
        }
    }

    /** The row ids of the last [n] rows — the ones just added at the end. */
    private suspend fun added(a: QueueState, n: Int): List<Int> {
        val tail = if (a.windowFrom + a.items.size < a.total) api.queue(a.id, around = a.total - 1) else a
        return tail.items.takeLast(n).mapNotNull { it.itemId }
    }

    /** Play this row of the queue on now. */
    fun jumpTo(row: Int) {
        val q = _now.value.queue ?: return
        val key = q.items.getOrNull(row)?.rowKey ?: return
        val index = (0 until exo.mediaItemCount).firstOrNull { exo.getMediaItemAt(it).mediaId == key }
        if (index == null) {
            // Not here yet: put on from that row all the same — the player holds for it and
            // starts it the moment it lands, as it does when a list is played from it.
            scope.launch { ops.withLock { _now.value.queue?.let { reconcile(it, startRow = row, autoplay = true) } } }
            return
        }
        exo.seekTo(index, 0)
        exo.prepare()
        exo.play()
    }

    fun move(from: Int, to: Int) {
        val q = _now.value.queue ?: return
        if (from == to) return
        // On screen at once; the house's answer replaces it a moment later.
        placed(q.id, q.items.getOrNull(from)?.itemId)
        val items = q.items.toMutableList().apply { add(to, removeAt(from)) }
        _now.value = _now.value.copy(queue = q.copy(items = items), row = items.indexOfFirst {
            it.rowKey == _now.value.track?.rowKey
        })
        unanswered.incrementAndGet()
        change("Moving", drawn = true) { api.moveInQueue(q.id, q.windowFrom + from, q.windowFrom + to) }
    }

    /** Picked rows dragged as one, to [to] among the rows that stay. */
    fun moveMany(froms: List<Int>, to: Int) {
        val q = _now.value.queue ?: return
        if (froms.size < 2) { froms.firstOrNull()?.let { move(it, to) }; return }
        val going = froms.mapNotNull { q.items.getOrNull(it) }
        // Laid down in the queue's order, not the order picked: the one lowest down is last.
        placed(q.id, froms.maxOrNull()?.let { q.items.getOrNull(it) }?.itemId)
        val stay = q.items.filterIndexed { i, _ -> i !in froms }
        val items = stay.take(to) + going + stay.drop(to)
        _now.value = _now.value.copy(queue = q.copy(items = items), row = items.indexOfFirst {
            it.rowKey == _now.value.track?.rowKey
        })
        unanswered.incrementAndGet()
        change("Moving", drawn = true) { api.moveManyInQueue(q.id, froms.map { q.windowFrom + it }, q.windowFrom + to) }
    }

    fun remove(row: Int) {
        val q = _now.value.queue ?: return
        val playingKey = _now.value.track?.rowKey
        val key = q.items.getOrNull(row)?.rowKey ?: return
        // Gone from the list at once, like a move; the song playing is left for the house's
        // answer to take away, since what plays next follows from it.
        if (key == playingKey) { change("Removing") { api.removeFromQueue(q.id, q.windowFrom + row) }; return }
        val items = q.items.filterIndexed { i, _ -> i != row }
        _now.value = _now.value.copy(queue = q.copy(items = items, total = q.total - 1),
            row = items.indexOfFirst { it.rowKey == playingKey })
        unanswered.incrementAndGet()
        change("Removing", drawn = true) { api.removeFromQueue(q.id, q.windowFrom + row) }
    }

    fun shuffle() {
        val q = _now.value.queue ?: return
        change("Shuffling") { api.shuffleQueue(q.id) }
    }

    fun cycleRepeat() {
        val q = _now.value.queue ?: return
        change("Repeat") { api.setRepeat(q.id, q.repeat.next) }
    }

    /** The queue playing is gone (deleted): nothing on, nothing to come back to. */
    fun forget() {
        scope.launch {
            ops.withLock {
                stopWaiting()
                exo.stop()
                exo.clearMediaItems()
                publish(queue = null, row = -1)
            }
        }
    }

    fun clear(origin: String? = null) {
        val q = _now.value.queue ?: return
        change("Clearing") { api.clearQueue(q.id, origin) }
    }

    /** The queue read again: after an error, or on coming back to the app. */
    fun refresh() {
        val id = _now.value.queue?.id?.takeIf { it > 0 } ?: return
        scope.launch {
            ops.withLock {
                // Only if that is still the queue on: something else (a handover, a jam)
                // may have put another on while this was waiting its turn.
                if (_now.value.queue?.id != id) return@withLock
                // A move on screen is still on its way: its answer brings the list.
                if (unanswered.get() > 0) return@withLock
                runCatching { api.queue(id, around = _now.value.queue?.let { it.windowFrom + _now.value.row }) }
                    .onSuccess { if (_now.value.queue?.id == id && unanswered.get() <= 0) reconcile(it) }
            }
        }
    }


    /** When the music stops by itself: a time (ms since boot clock), -1 for the song's end. */
    val sleep = MutableStateFlow<Long?>(null)
    private var sleepJob: Job? = null

    fun sleepIn(ms: Long?) {
        sleepJob?.cancel()
        if (ms == null) { sleep.value = null; return }
        val at = System.currentTimeMillis() + ms
        sleep.value = at
        sleepJob = scope.launch {
            kotlinx.coroutines.delay(ms)
            // The last half minute fades out rather than cutting.
            fadeAndPause()
        }
    }

    /** The row the music stops after, when it ends; null when it plays on. */
    val stopAfterKey = MutableStateFlow<String?>(null)

    /** Stop once this row has played (again: play on). The player pauses at its end, not into the next one. */
    fun stopAfter(rowKey: String?) {
        stopAfterKey.value = rowKey
        holdAtEnd()
        val name = _now.value.queue?.items?.firstOrNull { it.rowKey == rowKey }?.name
        notes.tryEmit(if (rowKey == null) "Playing on" else "Stopping after ${name ?: "that song"}")
    }

    private fun holdAtEnd() {
        exo.pauseAtEndOfMediaItems = stopAfterKey.value != null && exo.currentMediaItem?.mediaId == stopAfterKey.value
    }

    fun sleepAtEndOfSong() {
        sleepJob?.cancel()
        sleep.value = -1
        sleepJob = scope.launch {
            val id = exo.currentMediaItem?.mediaId
            while (exo.currentMediaItem?.mediaId == id && exo.playbackState != Player.STATE_ENDED) {
                val left = exo.duration - exo.currentPosition
                if (exo.duration > 0 && left in 0..400) break
                kotlinx.coroutines.delay(200)
            }
            exo.pause()
            sleep.value = null
        }
    }

    private suspend fun fadeAndPause() {
        val from = exo.volume
        for (i in 30 downTo 0) { exo.volume = from * i / 30f; kotlinx.coroutines.delay(500) }
        exo.pause()
        exo.volume = from
        sleep.value = null
    }

    private var rereadJob: Job? = null

    /** A song in the queue became playable, failed, or got new details: read it again, once. */
    fun trackChanged(id: Int) {
        val q = _now.value.queue ?: return
        if (q.items.none { it.id == id }) return
        reread()
    }

    private fun reread() {
        val q = _now.value.queue?.takeIf { it.id > 0 } ?: return
        rereadJob?.cancel()
        rereadJob = scope.launch {
            kotlinx.coroutines.delay(400)
            ops.withLock {
                // A move on screen still on its way: its own answer brings the list, and this
                // one would put the rows (and the one playing) back where they were for a moment.
                if (unanswered.get() > 0) return@withLock
                runCatching { api.queue(q.id, around = q.windowFrom + _now.value.row.coerceAtLeast(0)) }
                    .onSuccess { if (_now.value.queue?.id == q.id && unanswered.get() <= 0) reconcile(it) }
            }
        }
    }

    /** Another device (or this one) changed a queue. Only a newer one is read. */
    fun queueChanged(id: Int, rev: Int?) {
        val q = _now.value.queue ?: return
        if (id != q.id || (rev != null && rev <= q.rev)) return
        reread()
    }

    /** Taken from another screen that already holds the house's answer. */
    fun adopt(q: QueueState) {
        if (q.id == _now.value.queue?.id) scope.launch {
            ops.withLock { if (unanswered.get() <= 0 && q.id == _now.value.queue?.id) reconcile(q) }
        }
    }

    /** Details of a song changed (an edit): every copy of it in the queue shows them. */
    fun tookDetails(t: Track) {
        val q = _now.value.queue ?: return
        if (q.items.none { it.id == t.id }) return
        _now.value = _now.value.copy(queue = q.copy(items = q.items.map {
            if (it.id == t.id) t.copy(itemId = it.itemId, origin = it.origin) else it
        }))
    }

    /**
     * In someone else's jam the host's player keeps time: the buttons here ask it to
     * (action, position) rather than acting on this player.
     */
    @Volatile var remote: ((String, Long?) -> Unit)? = null

    fun toggle() {
        remote?.let { it(if (_now.value.playing) "pause" else "play", null); return }
        if (waiting != null) { stopWaiting(); exo.play(); publish(); return }
        if (exo.isPlaying) exo.pause() else {
            if (exo.playbackState == Player.STATE_IDLE) exo.prepare()
            if (exo.playbackState == Player.STATE_ENDED) exo.seekToDefaultPosition()
            exo.play()
        }
    }

    fun next() {
        remote?.let { it("next", null); return }
        // Held for a song on its way: next is the one already lined up after it.
        if (waiting != null) { stopWaiting(); exo.play(); publish(); return }
        if (exo.hasNextMediaItem()) exo.seekToNextMediaItem()
    }

    /** Back to the start of the song, unless it has only just begun. */
    fun previous() {
        remote?.let { it("previous", null); return }
        if (exo.currentPosition > 4_000 || !exo.hasPreviousMediaItem()) exo.seekTo(0) else exo.seekToPreviousMediaItem()
    }

    fun seek(ms: Long) {
        remote?.let { it("seek", ms); return }
        exo.seekTo(ms)
    }

    /**
     * A guest keeping step with the host: this queue, this row, this far in, playing or
     * not. Only what differs is touched — a drift under a second and a half is left be.
     */
    suspend fun follow(queueId: Int, itemId: Int?, trackId: Int?, positionMs: Long, playing: Boolean) {
        ops.withLock {
            if (_now.value.queue?.id != queueId) {
                reconcile(api.queue(queueId), autoplay = false)
            }
            var q = _now.value.queue ?: return
            var row = q.items.indexOfFirst { itemId != null && it.itemId == itemId }
                .takeIf { it >= 0 } ?: q.items.indexOfFirst { it.id == trackId }
            if (row < 0 && trackId != null) {
                // Outside the window this phone holds: read it around the host's song.
                q = api.queue(queueId); reconcile(q)
                row = q.items.indexOfFirst { it.id == trackId }
            }
            if (row >= 0) {
                val key = q.items[row].rowKey
                val index = (0 until exo.mediaItemCount).firstOrNull { exo.getMediaItemAt(it).mediaId == key }
                if (index != null && index != exo.currentMediaItemIndex) exo.seekTo(index, positionMs)
                else if (kotlin.math.abs(exo.currentPosition - positionMs) > 1500) exo.seekTo(positionMs)
            }
            if (exo.playbackState == Player.STATE_IDLE) exo.prepare()
            exo.playWhenReady = playing
        }
    }

    // ------------------------------------------------------------------ the house's side
    /** Playing a list kept on the phone, with the house out of reach: a queue of its own. */
    val isLocal get() = (_now.value.queue?.id ?: 0) < 0

    fun playLocal(tracks: List<Track>, start: Int, name: String) {
        if (tracks.isEmpty()) return
        val q = QueueState(id = -1, name = "$name · on this phone", items = tracks.map { it.copy(itemId = null) },
            total = tracks.size, cursorIndex = start)
        scope.launch { ops.withLock { reconcile(q, startRow = start, autoplay = true) } }
    }

    private fun saveCursor() {
        val pos = exo.currentPosition
        // In turn with the moves, and the row read once they are in: said by number while
        // a move was still on its way, it named a row of the old order, the house took the
        // wrong song for the one playing, and the next answer put the light on that one.
        scope.launch {
            ops.withLock {
                if (unanswered.get() > 0) return@withLock
                val q = _now.value.queue ?: return@withLock
                if (q.id < 0) return@withLock
                val row = _now.value.row.takeIf { it >= 0 } ?: return@withLock
                runCatching { api.setCursor(q.id, q.windowFrom + row, pos) }
            }
        }
    }

    /** A station's queue topped up, and a long queue's window moved, as the end nears. */
    private fun topUp() {
        val q = _now.value.queue ?: return
        if (q.id < 0) return
        val left = q.items.size - 1 - _now.value.row
        if (left > 3) return
        scope.launch {
            ops.withLock {
                runCatching {
                    when {
                        q.stationId != null -> api.extendStation(q.stationId, q.id)
                        q.isWindowed && q.windowFrom + q.items.size < q.total ->
                            api.queue(q.id, around = q.windowFrom + _now.value.row)
                        else -> null
                    }
                }.getOrNull()?.let { if (unanswered.get() <= 0) reconcile(it) }
            }
        }
    }

    /** Loudness: a loud master is turned down to the house's level, never a quiet one up. */
    private fun applyGain() {
        val g = _now.value.track?.gainDb ?: 0.0
        exo.volume = 10.0.pow(g.coerceAtMost(0.0) / 20).toFloat()
    }

    private fun openListen() {
        val t = _now.value.track ?: return
        if (listenTrack != t.id) {
            listenTrack = t.id
            listenMs = 0
        }
        if (exo.isPlaying && listenStartedAt == 0L) listenStartedAt = SystemClock.elapsedRealtime()
    }

    private fun pauseListen() {
        if (listenStartedAt != 0L) listenMs += SystemClock.elapsedRealtime() - listenStartedAt
        listenStartedAt = 0
    }

    /** A song left: counted, when it was listened to for more than a few seconds. */
    private fun closeListen(completed: Boolean) {
        pauseListen()
        val id = listenTrack ?: return
        val ms = listenMs
        listenTrack = null
        listenMs = 0
        if (ms < 5_000 && !completed) return
        scope.launch { runCatching { api.listen(id, ms, completed) } }
    }

    fun release() {
        closeListen(false)
        saver?.cancel()
        exo.release()
    }
}
