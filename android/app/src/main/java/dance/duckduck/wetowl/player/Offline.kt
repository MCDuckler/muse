@file:androidx.annotation.OptIn(androidx.media3.common.util.UnstableApi::class)

package dance.duckduck.wetowl.player

import android.content.Context
import android.net.Uri
import androidx.media3.database.StandaloneDatabaseProvider
import androidx.media3.datasource.DataSource
import androidx.media3.datasource.cache.CacheDataSource
import androidx.media3.datasource.cache.NoOpCacheEvictor
import androidx.media3.datasource.cache.SimpleCache
import androidx.media3.datasource.okhttp.OkHttpDataSource
import androidx.media3.exoplayer.offline.Download
import androidx.media3.exoplayer.offline.DownloadManager
import androidx.media3.exoplayer.offline.DownloadRequest
import dance.duckduck.wetowl.core.Api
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
 * Music kept on the phone, to play with no connection. A playlist (or a queue) is
 * "kept": every song on it is downloaded into a cache that is never evicted, and the
 * player reads through that cache first — so a kept song plays from the phone even
 * when the house can be reached. Songs on no kept list any more are let go.
 */
class Offline(private val context: Context, private val api: Api, private val scope: CoroutineScope) {
    /** Through the download service when the app runs for real; straight to the manager in tests. */
    var useService = true

    private val dir = File(context.filesDir, "offline")
    private val metaFile = File(dir, "kept.json")
    private val db = StandaloneDatabaseProvider(context)
    val cache = SimpleCache(File(dir, "audio"), NoOpCacheEvictor(), db)
    // The house over the network, and a file for a song this phone fetched itself.
    private val upstream = androidx.media3.datasource.DefaultDataSource.Factory(context, OkHttpDataSource.Factory(api.http))

    /** What the player reads through: the phone first, the house for anything not kept. */
    val dataSource: DataSource.Factory = CacheDataSource.Factory()
        .setCache(cache)
        .setUpstreamDataSourceFactory(upstream)
        // Only downloads go in; what is merely streamed is not kept.
        .setCacheWriteDataSinkFactory(null)
        .setFlags(CacheDataSource.FLAG_IGNORE_CACHE_ON_ERROR)

    val manager = DownloadManager(context, db, cache, upstream, Executors.newFixedThreadPool(2)).apply {
        maxParallelDownloads = 2
        minRetryCount = 3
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
        })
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
    }

    suspend fun clearAll() = withContext(Dispatchers.Main) { forgetAll() }
}
