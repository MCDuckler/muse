package dance.duckduck.wetowl.door

import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.channels.Channel
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.launch
import kotlinx.serialization.json.Json
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.booleanOrNull
import kotlinx.serialization.json.jsonPrimitive
import okhttp3.OkHttpClient
import okhttp3.Request
import okhttp3.Response
import okhttp3.WebSocket
import okhttp3.WebSocketListener
import okio.ByteString
import okio.ByteString.Companion.toByteString
import java.net.InetSocketAddress
import java.net.Socket
import java.nio.ByteBuffer
import java.util.concurrent.ConcurrentHashMap
import java.util.concurrent.TimeUnit
import java.util.concurrent.atomic.AtomicInteger
import java.util.concurrent.atomic.AtomicLong

/*
 * This phone opening the door to YouTube for the house's server.
 *
 * YouTube answers "where is this song's audio?" only when asked from a home or a mobile
 * connection, never from the datacenter the server lives in. So the phone keeps one
 * WebSocket open to the server, and the server's yt-dlp asks through it: each connection
 * yt-dlp wants is opened by the phone, from the phone's address, and the bytes are passed
 * along unread (the TLS runs end to end between yt-dlp and YouTube). The phone connects to
 * YouTube on 443 and nowhere else, whatever the server asks for.
 *
 * A port of app/lib/src/worker/exit_tunnel.dart; server/muse/exits.py is the other half
 * and has to agree on every byte of a frame.
 */

object ExitFrame {
    const val HELLO = 0
    const val OPEN = 1
    const val OPENED = 2
    const val REFUSED = 3
    const val DATA = 4
    const val CLOSE = 5
    const val CREDIT = 6
    /** From the server, on stream 0: a song for this phone to fetch itself. */
    const val PULL = 7
}

/** How much may be sent on one stream before hearing it arrived. */
const val EXIT_WINDOW = 256 * 1024

/** The most one frame carries. */
private const val PIECE = 64 * 1024

fun exitFrame(kind: Int, stream: Int, payload: ByteArray = ByteArray(0)): ByteString {
    val b = ByteBuffer.allocate(5 + payload.size)
    b.put(kind.toByte()).putInt(stream).put(payload)
    return b.array().toByteString()
}

private val HOST_NAME = Regex("^[a-z0-9.-]+$")
private val YOUTUBE = listOf("youtube.com", "googlevideo.com", "ytimg.com", "youtubei.googleapis.com")

/** Where this phone will connect for the server: YouTube's own names, on 443. */
fun exitMayReach(host: String, port: Int): Boolean {
    if (port != 443) return false
    val h = host.lowercase()
    if (!HOST_NAME.matches(h) || h.startsWith(".") || ".." in h) return false
    return YOUTUBE.any { h == it || h.endsWith(".$it") }
}

/** The door's address on a server: the same host, over a WebSocket. */
fun exitUrlFor(base: String): String {
    val b = base.trimEnd('/')
    return when {
        b.startsWith("https://") -> "wss://" + b.removePrefix("https://")
        b.startsWith("http://") -> "ws://" + b.removePrefix("http://")
        else -> b
    } + "/internal/exit"
}

class ExitTunnel(
    http: OkHttpClient,
    private val url: () -> String,
    private val token: () -> String?,
    /** What this phone says about itself; asked again by [sayHello]. */
    private val hello: () -> JsonObject,
    /** What the server asks this phone to fetch itself. */
    private val onPull: (JsonObject) -> Unit,
    private val scope: CoroutineScope,
    private val maxStreams: Int = 6,
    private val log: (String) -> Unit = {},
    /** How a connection to YouTube is made: tests point it somewhere local. */
    private val connect: (host: String, port: Int) -> Socket = { host, port ->
        Socket().apply { connect(InetSocketAddress(host, port), 15_000); tcpNoDelay = true }
    },
) {
    enum class State { OFF, CONNECTING, OPEN, WAITING, REFUSED }

    // A client of its own: never the house's, which adds the sign-in to what it sends,
    // and with no read timeout — the door is quiet for minutes at a time.
    private val client = http.newBuilder()
        .readTimeout(0, TimeUnit.MILLISECONDS)
        .pingInterval(20, TimeUnit.SECONDS)
        .build()

    val state = MutableStateFlow(State.OFF)
    @Volatile var problem: String? = null; private set
    val opened = AtomicInteger()
    val bytes = AtomicLong()
    val streams get() = links.size

    @Volatile private var ws: WebSocket? = null
    private val links = ConcurrentHashMap<Int, Link>()
    @Volatile var wanted = false; private set
    @Volatile private var dialing = false
    private var failures = 0
    private var again: Job? = null

    private inner class Link(val sid: Int, val socket: Socket) {
        val lock = Object()
        var unacked = 0 // guarded by lock
        val toYoutube = Channel<ByteArray>(Channel.UNLIMITED)
        var reader: Thread? = null
        var writer: Job? = null
    }

    @Synchronized fun start() {
        if (wanted) return
        wanted = true
        problem = null
        failures = 0
        open()
    }

    @Synchronized fun stop() {
        wanted = false
        again?.cancel(); again = null
        val w = ws
        ws = null
        dropAll()
        w?.close(1000, null)
        state.value = State.OFF
    }

    /** Tell the server again what this phone is like: on Wi-Fi now, say. */
    fun sayHello() { send(exitFrame(ExitFrame.HELLO, 0, hello().toString().toByteArray())) }

    @Synchronized private fun open() {
        if (!wanted || ws != null || dialing) return
        val t = token()
        if (t == null) {
            problem = "not signed in"
            state.value = State.REFUSED
            return
        }
        dialing = true
        state.value = State.CONNECTING
        val req = try {
            Request.Builder().url(url()).header("Authorization", "Bearer $t").build()
        } catch (e: IllegalArgumentException) {
            dialing = false; problem = e.message; later(); return
        }
        client.newWebSocket(req, Listener())
    }

    private inner class Listener : WebSocketListener() {
        override fun onOpen(webSocket: WebSocket, response: Response) {
            synchronized(this@ExitTunnel) {
                dialing = false
                if (!wanted) { webSocket.close(1000, null); return }
                ws = webSocket
                problem = null
                failures = 0
                state.value = State.OPEN
            }
            log("door open")
            sayHello()
        }

        override fun onMessage(webSocket: WebSocket, bytes: ByteString) {
            if (webSocket === ws) heard(bytes.toByteArray())
        }

        override fun onClosing(webSocket: WebSocket, code: Int, reason: String) {
            webSocket.close(1000, null)
            closed(webSocket, code)
        }

        override fun onClosed(webSocket: WebSocket, code: Int, reason: String) = closed(webSocket, code)

        override fun onFailure(webSocket: WebSocket, t: Throwable, response: Response?) {
            synchronized(this@ExitTunnel) {
                dialing = false
                if (ws != null && ws !== webSocket) return
                ws = null
                dropAll()
                // Turned down at the door: the token is not one the server knows any more.
                if (response?.code == 401 || response?.code == 403) {
                    problem = "the server did not let this device in"
                    wanted = false
                    state.value = State.REFUSED
                } else {
                    problem = t.message ?: t.javaClass.simpleName
                    later()
                }
            }
        }
    }

    @Synchronized private fun closed(webSocket: WebSocket, code: Int) {
        if (ws !== webSocket) return
        ws = null
        dropAll()
        when (code) {
            4401, 4403 -> {
                wanted = false
                if (problem == null) problem = "the server did not let this device in"
                state.value = State.REFUSED
            }
            4000 -> {
                // Replaced by a newer door for this same device: knocking again would only shut it.
                wanted = false
                problem = "opened again elsewhere for this device"
                state.value = State.REFUSED
            }
            else -> later()
        }
    }

    private fun later() {
        if (!wanted) return
        failures += 1
        val steps = listOf(1, 2, 5, 10, 30, 60)
        val wait = steps[(failures - 1).coerceIn(0, steps.size - 1)]
        state.value = State.WAITING
        again?.cancel()
        again = scope.launch {
            delay(wait * 1000L)
            synchronized(this@ExitTunnel) { again = null }
            open()
        }
    }

    private fun send(frame: ByteString) { ws?.send(frame) }

    private fun heard(raw: ByteArray) {
        if (raw.size < 5) return
        val head = ByteBuffer.wrap(raw)
        val kind = raw[0].toInt() and 0xff
        val sid = head.getInt(1)
        val payload = raw.copyOfRange(5, raw.size)
        when (kind) {
            ExitFrame.HELLO -> if (sid == 0) runCatching {
                val said = Json.parseToJsonElement(payload.decodeToString()) as? JsonObject
                if (said?.get("ok")?.jsonPrimitive?.booleanOrNull == false) {
                    problem = said["why"]?.jsonPrimitive?.content ?: "refused"
                    wanted = false
                    state.value = State.REFUSED
                }
            }
            ExitFrame.PULL -> if (sid == 0) runCatching {
                (Json.parseToJsonElement(payload.decodeToString()) as? JsonObject)?.let(onPull)
            }
            ExitFrame.OPEN -> {
                if (payload.size < 3) return
                val port = ByteBuffer.wrap(payload).getShort(0).toInt() and 0xffff
                val host = payload.copyOfRange(2, payload.size).decodeToString()
                scope.launch(Dispatchers.IO) { openFor(sid, host, port) }
            }
            ExitFrame.DATA -> links[sid]?.toYoutube?.trySend(payload)
            ExitFrame.CREDIT -> {
                val link = links[sid] ?: return
                if (payload.size < 4) return
                val n = ByteBuffer.wrap(payload).getInt(0)
                synchronized(link.lock) {
                    link.unacked = (link.unacked - n).coerceAtLeast(0)
                    link.lock.notifyAll()
                }
            }
            ExitFrame.CLOSE -> {
                val link = links.remove(sid) ?: return
                // What the server already sent goes to YouTube first; the writer closes it after.
                link.toYoutube.close()
            }
        }
    }

    private fun openFor(sid: Int, host: String, port: Int) {
        if (!exitMayReach(host, port)) {
            send(exitFrame(ExitFrame.REFUSED, sid, "not somewhere this phone goes".toByteArray())); return
        }
        if (links.size >= maxStreams) {
            send(exitFrame(ExitFrame.REFUSED, sid, "too many at once".toByteArray())); return
        }
        val socket = try {
            connect(host, port)
        } catch (e: Exception) {
            send(exitFrame(ExitFrame.REFUSED, sid, (e.message ?: "could not connect").toByteArray())); return
        }
        if (ws == null) { runCatching { socket.close() }; return }
        val link = Link(sid, socket)
        links[sid] = link
        opened.incrementAndGet()
        send(exitFrame(ExitFrame.OPENED, sid))

        // The server's bytes, on to YouTube one after another, each acknowledged.
        link.writer = scope.launch(Dispatchers.IO) {
            try {
                val out = socket.getOutputStream()
                for (chunk in link.toYoutube) {
                    out.write(chunk); out.flush()
                    bytes.addAndGet(chunk.size.toLong())
                    send(exitFrame(ExitFrame.CREDIT, sid, ByteBuffer.allocate(4).putInt(chunk.size).array()))
                }
            } catch (e: Exception) {
                drop(link, tell = true)
            } finally {
                // Closed by the server: the socket goes once the last of it is written.
                if (links[sid] !== link) runCatching { socket.close() }
            }
        }

        // What YouTube sends, on to the server as far as the window allows.
        link.reader = Thread({
            val buf = ByteArray(PIECE)
            try {
                val input = socket.getInputStream()
                while (true) {
                    val n = input.read(buf)
                    if (n < 0) break
                    synchronized(link.lock) {
                        while (link.unacked >= EXIT_WINDOW && links[sid] === link) link.lock.wait(1000)
                        link.unacked += n
                    }
                    if (links[sid] !== link) return@Thread
                    send(exitFrame(ExitFrame.DATA, sid, buf.copyOf(n)))
                    bytes.addAndGet(n.toLong())
                }
                drop(link, tell = true)
            } catch (e: Exception) {
                drop(link, tell = true)
            }
        }, "door-$sid").apply { isDaemon = true; start() }
    }

    private fun drop(link: Link, tell: Boolean) {
        if (!links.remove(link.sid, link)) return
        link.toYoutube.close()
        link.writer?.cancel()
        runCatching { link.socket.close() }
        synchronized(link.lock) { link.lock.notifyAll() }
        if (tell) send(exitFrame(ExitFrame.CLOSE, link.sid))
    }

    private fun dropAll() { links.values.toList().forEach { drop(it, tell = false) } }
}
