@file:androidx.annotation.OptIn(androidx.media3.common.util.UnstableApi::class)

package dance.duckduck.wetowl.player

import android.content.Context
import android.net.Uri
import androidx.media3.database.StandaloneDatabaseProvider
import androidx.media3.datasource.DataSource
import androidx.media3.datasource.cache.CacheDataSource
import androidx.media3.datasource.cache.ContentMetadata
import androidx.media3.datasource.cache.LeastRecentlyUsedCacheEvictor
import androidx.media3.datasource.cache.NoOpCacheEvictor
import androidx.media3.datasource.cache.SimpleCache
import androidx.media3.datasource.okhttp.OkHttpDataSource
import androidx.media3.exoplayer.offline.Download
import androidx.media3.exoplayer.offline.DownloadManager
import androidx.media3.exoplayer.offline.DownloadRequest
import androidx.media3.exoplayer.scheduler.Requirements
import dance.duckduck.wetowl.core.Api
import dance.duckduck.wetowl.core.DataPrefs
import dance.duckduck.wetowl.core.Prefs
import dance.duckduck.wetowl.core.Track
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import kotlinx.serialization.json.JsonArray
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.JsonPrimitive
import kotlinx.serialization.json.buildJsonArray
import kotlinx.serialization.json.buildJsonObject
import kotlinx.serialization.json.jsonArray
import kotlinx.serialization.json.jsonObject
import kotlinx.serialization.json.put
import java.io.File
import java.util.concurrent.Executors

/** A list kept on the phone: its name, and its songs as they were when last synced. */
data class KeptList(val key: String, val name: String, val tracks: List<Track>)

/** The cache key a song's audio is kept under: the same whatever address it streams from. */
fun cacheKey(trackId: Int) = "track-$trackId"

/**
 * The key a streamed song is kept under: the song, which file it is, and which copy (the
 * whole song or the house's lighter one). The address can't be the key — a stream key in
 * it changes every session. Null where nothing tells this file from the next one the song
 * might get (an older house): then it is not kept, rather than kept wrong.
 */
fun streamKey(t: Track, saver: Boolean): String? {
    val file = t.audioVersion ?: t.bytes?.let { "b$it" } ?: return null
    return "track-${t.id}-$file-${if (saver) "saver" else "full"}"
}

/** A key of the kept songs ([cacheKey]) rather than of the streamed ones ([streamKey]). */
internal fun isKeptKey(key: String?) = key != null && key.startsWith("track-") && key.drop(6).all(Char::isDigit)

/** Songs kept on the phone come down on Wi-Fi only, or over any connection. */
fun requirementsFor(wifiOnly: Boolean) =
    Requirements(if (wifiOnly) Requirements.NETWORK_UNMETERED else Requirements.NETWORK)

/** What streamed songs may take up before the least played go. */
const val STREAMED_BYTES = 512L * 1024 * 1024

/**
 * Music kept on the phone, to play with no connection. A playlist (or a queue) is
 * "kept": every song on it is downloaded into a cache that is never evicted, and the
 * player reads through that cache first — so a kept song plays from the phone even
 * when the house can be reached. Songs on no kept list any more are let go.
 */
class Offline(
    private val context: Context,
    private val api: Api,
    private val scope: CoroutineScope,
    private val prefs: Prefs? = null,
) {
    /** Through the download service when the app runs for real; straight to the manager in tests. */
    var useService = true

    private val dir = File(context.filesDir, "offline")
    private val metaFile = File(dir, "kept.json")
    private val db = StandaloneDatabaseProvider(context)
    val cache = SimpleCache(File(dir, "audio"), NoOpCacheEvictor(), db)

    /**
     * What was streamed, kept so that playing it again costs no data: the least played go
     * first past [STREAMED_BYTES]. In the cache folder, which Android may empty when it is
     * short of room — this is only ever a copy of what the house has.
     */
    val streamed = SimpleCache(File(context.cacheDir, "streamed"), LeastRecentlyUsedCacheEvictor(STREAMED_BYTES), db)

    // The house over the network, and a file for a song this phone fetched itself.
    private val upstream = androidx.media3.datasource.DefaultDataSource.Factory(context, OkHttpDataSource.Factory(api.http))

    private val fromKept = CacheDataSource.Factory()
        .setCache(cache)
        .setUpstreamDataSourceFactory(upstream)
        // Only downloads go in here.
        .setCacheWriteDataSinkFactory(null)
        .setFlags(CacheDataSource.FLAG_IGNORE_CACHE_ON_ERROR)

    private val streamedKept = CacheDataSource.Factory()
        .setCache(streamed)
        .setUpstreamDataSourceFactory(upstream)
        .setFlags(CacheDataSource.FLAG_IGNORE_CACHE_ON_ERROR)

    private val streamedOnly = CacheDataSource.Factory()
        .setCache(streamed)
        .setUpstreamDataSourceFactory(upstream)
        .setCacheWriteDataSinkFactory(null)
        .setFlags(CacheDataSource.FLAG_IGNORE_CACHE_ON_ERROR)

    private fun keepStreamed() = prefs?.liveFlag(DataPrefs.KEEP_STREAMED, true)?.value ?: true

    /**
     * What the player reads through. A kept song ([cacheKey]) from the kept songs, as
     * always; a streamed one ([streamKey]) through the streamed songs, written there as it
     * plays when that is wanted; anything else (a file, a song with no key) as it is.
     */
    val dataSource: DataSource.Factory = ByKey { key ->
        when {
            isKeptKey(key) -> fromKept
            key != null && key.startsWith("track-") -> if (keepStreamed()) streamedKept else streamedOnly
            else -> upstream
        }
    }

    val manager = DownloadManager(context, db, cache, upstream, Executors.newFixedThreadPool(2)).apply {
        maxParallelDownloads = 2
        minRetryCount = 3
        requirements = requirementsFor(prefs?.liveFlag(DataPrefs.WIFI_ONLY, true)?.value ?: false)
    }

    /** Songs are waiting to be kept, and only a Wi-Fi connection will let them come. */
    val waitingForWifi = MutableStateFlow(false)

    /** How much the streamed songs take up. */
    val streamedBytes = MutableStateFlow(0L)

    /** Whether the song's audio is whole in the kept songs: then it plays from there. */
    fun hasWhole(id: Int): Boolean = id in onPhone.value || runCatching {
        val key = cacheKey(id)
        val length = ContentMetadata.getContentLength(cache.getContentMetadata(key))
        length > 0 && cache.isCached(key, 0, length)
    }.getOrDefault(false)

    /** Every streamed song let go (the kept ones stay). */
    suspend fun clearStreamed() = withContext(Dispatchers.IO) {
        runCatching { streamed.keys.toList().forEach(streamed::removeResource) }
        streamedBytes.value = runCatching { streamed.cacheSpace }.getOrDefault(0L)
    }

    fun countStreamed() {
        scope.launch(Dispatchers.IO) { streamedBytes.value = runCatching { streamed.cacheSpace }.getOrDefault(0L) }
    }

    private fun waitingAgain() {
        waitingForWifi.value = manager.currentDownloads.any { it.state == Download.STATE_QUEUED } &&
            (manager.notMetRequirements and Requirements.NETWORK_UNMETERED) != 0
    }

    val kept = MutableStateFlow<List<KeptList>>(emptyList())
    /** Songs whose audio is whole on the phone. */
    val onPhone = MutableStateFlow<Set<Int>>(emptySet())
    /** Songs being kept right now, and how far along (0–100). */
    val keeping = MutableStateFlow<Map<Int, Float>>(emptyMap())
    val bytes = MutableStateFlow(0L)

    init {
        dir.mkdirs()
        kept.value = readMeta()
        manager.addListener(object : DownloadManager.Listener {
            override fun onDownloadChanged(m: DownloadManager, d: Download, e: Exception?) = recount()
            override fun onDownloadRemoved(m: DownloadManager, d: Download) = recount()
            override fun onInitialized(m: DownloadManager) = recount()
            override fun onWaitingForRequirementsChanged(m: DownloadManager, waiting: Boolean) = waitingAgain()
            override fun onRequirementsStateChanged(m: DownloadManager, r: Requirements, notMet: Int) = waitingAgain()
        })
        // On Wi-Fi only, or not: followed as the setting changes, and the waiting let go at once.
        prefs?.let { p ->
            scope.launch {
                p.liveFlag(DataPrefs.WIFI_ONLY, true).collect { manager.requirements = requirementsFor(it); waitingAgain() }
            }
        }
        countStreamed()
        manager.resumeDownloads()
        scope.launch {
            while (true) {
                if (manager.currentDownloads.isNotEmpty()) recount()
                kotlinx.coroutines.delay(1000)
            }
        }
    }

    private fun idOf(d: Download) = d.request.id.removePrefix("track-").toIntOrNull()

    private var recountJob: kotlinx.coroutines.Job? = null

    /**
     * What is on the phone, counted again — at most a few times a second, and the reading
     * of the downloads' records off the main thread. Every download's every change asks for
     * this: with a big list being kept that was hundreds of reads a second, on the thread
     * that draws, which froze the app while the music (elsewhere) played on.
     */
    private var recountAgain = false

    private fun recount() {
        // A change while a count is under way is counted again after it, not dropped.
        if (recountJob?.isActive == true) { recountAgain = true; return }
        recountJob = scope.launch {
          do {
            recountAgain = false
            kotlinx.coroutines.delay(250)
            val (done, space) = withContext(Dispatchers.IO) {
                val done = mutableSetOf<Int>()
                runCatching {
                    manager.downloadIndex.getDownloads().use { c ->
                        while (c.moveToNext()) {
                            val d = c.download
                            val id = idOf(d) ?: continue
                            if (d.state == Download.STATE_COMPLETED) done += id
                        }
                    }
                }
                done to runCatching { cache.cacheSpace }.getOrDefault(0L)
            }
            val going = mutableMapOf<Int, Float>()
            for (d in manager.currentDownloads) {
                val id = idOf(d) ?: continue
                if (d.state != Download.STATE_COMPLETED) going[id] = d.percentDownloaded.coerceAtLeast(0f)
            }
            if (onPhone.value != done) onPhone.value = done
            if (keeping.value != going) keeping.value = going
            bytes.value = space
            waitingAgain()
          } while (recountAgain)
        }
    }

    fun isKept(key: String) = kept.value.any { it.key == key }

    /** Keep this list on the phone (again: its songs as they are now). */
    fun keep(key: String, name: String, tracks: List<Track>) {
        val list = KeptList(key, name, tracks.filter { it.isReady || it.id in onPhone.value })
        kept.value = kept.value.filter { it.key != key } + list
        writeMeta()
        sync()
    }

    fun forget(key: String) {
        kept.value = kept.value.filter { it.key != key }
        writeMeta()
        sync()
    }

    fun forgetAll() {
        kept.value = emptyList()
        writeMeta()
        manager.removeAllDownloads()
    }

    private var syncJob: kotlinx.coroutines.Job? = null

    /**
     * Every song on a kept list asked for; every song on none let go. The list is worked
     * out off the main thread, the service started once (not once per song: hundreds of
     * service starts in a row were what froze the app on keeping a big playlist), and the
     * songs handed to the manager in small batches between frames.
     */
    fun sync() {
        syncJob?.cancel()
        syncJob = scope.launch {
            val lists = kept.value
            val have = onPhone.value
            val (adds, drops) = withContext(Dispatchers.IO) {
                val want = lists.flatMap { it.tracks }.associateBy { it.id }
                val adds = want.mapNotNull { (id, t) ->
                    if (id in have) return@mapNotNull null
                    val url = api.streamUrl(t) ?: return@mapNotNull null
                    DownloadRequest.Builder(cacheKey(id), Uri.parse(url))
                        .setCustomCacheKey(cacheKey(id)).setData(t.name.toByteArray()).build()
                }
                val drops = mutableListOf<String>()
                runCatching {
                    manager.downloadIndex.getDownloads().use { c ->
                        while (c.moveToNext()) { val d = c.download; if (idOf(d) !in want.keys) drops += d.request.id }
                    }
                }
                adds to drops
            }
            adds.forEachIndexed { i, req ->
                if (i == 0 && useService) runCatching {
                    // The first through the service, which starts it (in the foreground, with
                    // its notification); the rest straight to the manager it runs.
                    androidx.media3.exoplayer.offline.DownloadService.sendAddDownload(context, OfflineService::class.java, req, false)
                }.onFailure { manager.addDownload(req) }
                else manager.addDownload(req)
                if (i % 40 == 39) kotlinx.coroutines.yield()
            }
            drops.forEach(manager::removeDownload)
            recount()
        }
    }

    /** Kept lists read again from the house, for the ones that are playlists. */
    suspend fun refresh(read: suspend (String) -> Pair<String, List<Track>>?) {
        for (k in kept.value) {
            val fresh = runCatching { read(k.key) }.getOrNull() ?: continue
            kept.value = kept.value.map { if (it.key == k.key) KeptList(k.key, fresh.first, fresh.second.filter { t -> t.isReady }) else it }
        }
        writeMeta()
        sync()
    }

    /** Every kept song, once each, for playing with nothing else to go on. */
    fun keptTracks(): List<Track> = kept.value.flatMap { it.tracks }.distinctBy { it.id }.filter { it.id in onPhone.value }

    // ------------------------------------------------------------------ meta on disk
    private fun writeMeta() {
        val lists = kept.value
        scope.launch(Dispatchers.IO) {
            val json = buildJsonArray {
                lists.forEach { l ->
                    add(buildJsonObject {
                        put("key", l.key); put("name", l.name)
                        put("tracks", buildJsonArray { l.tracks.forEach { add(trackJson(it)) } })
                    })
                }
            }
            runCatching { metaFile.writeText(json.toString()) }
        }
    }

    private fun readMeta(): List<KeptList> = runCatching {
        Api.JSON.parseToJsonElement(metaFile.readText()).jsonArray.map { e ->
            val o = e.jsonObject
            KeptList((o["key"] as JsonPrimitive).content, (o["name"] as JsonPrimitive).content,
                (o["tracks"] as JsonArray).map { Track.from(it.jsonObject) })
        }
    }.getOrDefault(emptyList())

    private fun trackJson(t: Track): JsonObject = buildJsonObject {
        put("id", t.id); put("title", t.title); t.displayTitle?.let { put("display_title", it) }
        put("artists", buildJsonArray { t.artists.forEach { add(JsonPrimitive(it)) } })
        t.album?.let { put("album", it) }; t.durationMs?.let { put("duration_ms", it) }
        put("state", t.state); t.coverUrl?.let { put("cover_url", it) }; t.coverColor?.let { put("cover_color", it) }
        t.coverVersion?.let { put("cover_version", it) }; t.streamUrl?.let { put("stream_url", it) }
        t.gainDb?.let { put("gain_db", it) }
        t.audioVersion?.let { put("audio_version", it) }; t.bytes?.let { put("bytes", it) }
    }

    suspend fun clearAll() = withContext(Dispatchers.Main) { forgetAll() }
}
