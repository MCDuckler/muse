package dance.duckduck.wetowl.door

import dance.duckduck.wetowl.core.Api
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.delay
import kotlinx.coroutines.withContext
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.buildJsonObject
import kotlinx.serialization.json.intOrNull
import kotlinx.serialization.json.jsonPrimitive
import kotlinx.serialization.json.longOrNull
import kotlinx.serialization.json.put
import okhttp3.HttpUrl.Companion.toHttpUrlOrNull
import okhttp3.MediaType.Companion.toMediaType
import okhttp3.MultipartBody
import okhttp3.OkHttpClient
import okhttp3.Request
import okhttp3.RequestBody.Companion.toRequestBody
import java.io.ByteArrayOutputStream
import java.io.File
import java.util.concurrent.ConcurrentHashMap
import java.util.concurrent.TimeUnit
import java.util.concurrent.atomic.AtomicInteger
import java.util.concurrent.atomic.AtomicLong

/*
 * A song this phone fetches itself, on the server's word.
 *
 * The server asks YouTube through the door and so learns where the audio is. That address
 * works from the phone's own connection and usually not from the server's, so for a phone
 * that says it can, the server sends the address instead. The phone fetches it, makes
 * YouTube's pieces one plain m4a, plays it from its own disk at once, and hands the house
 * its copy.
 *
 * A port of app/lib/src/worker/door_pull.dart.
 */

class PullOrder(val job: Int, val track: Int, val url: String, val headers: Map<String, String>,
                val bytes: Long?, val chunk: Long?) {
    companion object {
        fun from(o: JsonObject): PullOrder? {
            val job = o["job"]?.jsonPrimitive?.intOrNull ?: return null
            val track = o["track"]?.jsonPrimitive?.intOrNull ?: return null
            val url = o["url"]?.jsonPrimitive?.content ?: return null
            val headers = (o["headers"] as? JsonObject)?.mapValues { it.value.jsonPrimitive.content } ?: emptyMap()
            return PullOrder(job, track, url, headers, o["bytes"]?.jsonPrimitive?.longOrNull,
                o["chunk"]?.jsonPrimitive?.longOrNull)
        }
    }
}

class PullFailed(why: String) : Exception(why)

class DoorPuller(
    private val api: Api,
    private val keepDir: File,
    private val onArrived: (track: Int, file: File) -> Unit,
    private val log: (String) -> Unit = {},
) {
    // YouTube's own client: the house's would add the sign-in to what it sends.
    private val youtube = OkHttpClient.Builder()
        .connectTimeout(15, TimeUnit.SECONDS)
        .readTimeout(30, TimeUnit.SECONDS)
        .build()

    /** Songs fetched here, by track: what the player plays from. */
    val kept = ConcurrentHashMap<Int, File>()
    private val working = ConcurrentHashMap.newKeySet<Int>()
    val pulled = AtomicInteger()
    val failed = AtomicInteger()
    val bytes = AtomicLong()
    val busy: Int get() = working.size

    /** Fetch, keep, hand in. Never throws: what went wrong is told to the server. */
    suspend fun pull(order: PullOrder) = withContext(Dispatchers.IO) {
        if (!working.add(order.job)) return@withContext
        try {
            val raw = try {
                fetch(order)
            } catch (e: Exception) {
                failed.incrementAndGet()
                log("could not fetch track ${order.track} myself: ${e.message}")
                tell(order, e.message ?: "failed")
                return@withContext
            }
            bytes.addAndGet(raw.size.toLong())
            // One plain file, which any player plays; as it came when it is not in pieces.
            val song = wholeM4a(raw) ?: raw
            keepDir.mkdirs()
            val file = File(keepDir, "${order.track}.m4a")
            file.writeBytes(song)
            kept[order.track] = file
            withContext(Dispatchers.Main) { onArrived(order.track, file) }
            handIn(order, song, raw.size)
            pulled.incrementAndGet()
        } finally {
            working.remove(order.job)
        }
    }

    private fun fetch(order: PullOrder): ByteArray {
        val url = order.url.toHttpUrlOrNull() ?: throw PullFailed("not an address: ${order.url}")
        if (url.scheme != "https" || !exitMayReach(url.host, 443)) {
            throw PullFailed("not somewhere this phone fetches from: ${url.host}")
        }
        // Always a piece at a time, with the piece named in the address as yt-dlp does it:
        // asked for whole, YouTube hands a song over at the speed it plays.
        val total = order.bytes
        val chunk = order.chunk ?: (10L * 1024 * 1024)
        val out = ByteArrayOutputStream(total?.toInt() ?: (4 * 1024 * 1024))
        var from = 0L
        var n = 0
        while (total == null || from < total) {
            val to = (if (total != null && from + chunk > total) total else from + chunk) - 1
            val piece = get(url.newBuilder().setQueryParameter("range", "$from-$to").build().toString(), order.headers)
            out.write(piece)
            if (total == null && (piece.size < chunk || n > 100)) break
            if (total != null && piece.size.toLong() != to - from + 1) throw PullFailed("got ${out.size()} bytes of $total")
            from += chunk; n++
        }
        if (out.size() == 0) throw PullFailed("YouTube sent nothing")
        return out.toByteArray()
    }

    private fun get(url: String, headers: Map<String, String>): ByteArray {
        val b = Request.Builder().url(url)
        // Not these: the client sets them itself, and a stale one breaks the request.
        headers.forEach { (k, v) -> if (k.lowercase() !in setOf("host", "content-length", "accept-encoding")) b.header(k, v) }
        youtube.newCall(b.build()).execute().use { res ->
            if (res.code != 200 && res.code != 206) throw PullFailed("YouTube said ${res.code}")
            return res.body.bytes()
        }
    }

    private suspend fun handIn(order: PullOrder, song: ByteArray, fetched: Int) {
        for (attempt in 0 until 3) {
            try {
                val meta = buildJsonObject { put("track_id", order.track); put("bytes", fetched) }.toString()
                val body = MultipartBody.Builder().setType(MultipartBody.FORM)
                    .addFormDataPart("meta", meta)
                    .addFormDataPart("audio", "song.m4a", song.toRequestBody("audio/mp4".toMediaType()))
                    .build()
                val req = Request.Builder().url(api.url("/internal/exit/jobs/${order.job}/audio")).post(body).build()
                val client = api.http.newBuilder().writeTimeout(3, TimeUnit.MINUTES).readTimeout(3, TimeUnit.MINUTES).build()
                client.newCall(req).execute().use { res ->
                    val said = res.body.string()
                    if (res.code == 200) { log("handed in track ${order.track}"); return }
                    // Taken by somebody else, or not a song: asking again changes nothing.
                    if (res.code in setOf(400, 409, 413)) { log("the house did not take track ${order.track}: $said"); return }
                }
            } catch (e: Exception) {
                log("handing in track ${order.track} failed: ${e.message}")
            }
            delay(2000L shl attempt)
        }
    }

    private fun tell(order: PullOrder, why: String) {
        runCatching {
            val req = Request.Builder().url(api.url("/internal/exit/jobs/${order.job}/failed"))
                .post(buildJsonObject { put("why", why) }.toString().toRequestBody("application/json".toMediaType()))
                .build()
            api.http.newCall(req).execute().close()
        } // The server gives it back by itself after a few minutes otherwise.
    }

    /** Songs fetched here more than [ageMs] ago, off the disk: by then the house has them. */
    fun tidy(ageMs: Long = 12 * 3600_000L) {
        val cutoff = System.currentTimeMillis() - ageMs
        keepDir.listFiles()?.forEach { f -> if (f.lastModified() < cutoff) runCatching { f.delete() } }
    }
}
