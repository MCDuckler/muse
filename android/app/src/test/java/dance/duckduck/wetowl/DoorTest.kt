package dance.duckduck.wetowl

import dance.duckduck.wetowl.door.EXIT_WINDOW
import dance.duckduck.wetowl.door.ExitFrame
import dance.duckduck.wetowl.door.ExitTunnel
import dance.duckduck.wetowl.door.exitFrame
import dance.duckduck.wetowl.door.exitMayReach
import dance.duckduck.wetowl.door.exitUrlFor
import dance.duckduck.wetowl.door.wholeM4a
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.cancel
import kotlinx.serialization.json.buildJsonObject
import kotlinx.serialization.json.put
import mockwebserver3.MockResponse
import mockwebserver3.MockWebServer
import okhttp3.OkHttpClient
import okhttp3.Response
import okhttp3.WebSocket
import okhttp3.WebSocketListener
import okio.ByteString
import org.junit.Assert.assertArrayEquals
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Assume.assumeTrue
import org.junit.Test
import java.io.File
import java.net.ServerSocket
import java.net.Socket
import java.nio.ByteBuffer
import java.util.concurrent.CopyOnWriteArrayList
import kotlin.concurrent.thread

/**
 * The phone's door to YouTube: the m4a made whole (judged by ffmpeg, when this machine
 * has it), where the phone may connect, and the tunnel against a pretend house speaking
 * the frames server/muse/exits.py speaks, with a pretend YouTube on a local port.
 */
class DoorTest {
    private fun ffmpeg(): Boolean = runCatching {
        ProcessBuilder("ffmpeg", "-version").redirectErrorStream(true).start().apply { inputStream.readBytes() }.waitFor() == 0
    }.getOrDefault(false)

    private fun run(vararg args: String): String {
        val p = ProcessBuilder(*args).start()
        val out = p.inputStream.readBytes().decodeToString()
        p.errorStream.readBytes()
        p.waitFor()
        return out.trim()
    }

    private fun topBoxes(b: ByteArray): List<String> {
        val d = ByteBuffer.wrap(b)
        val out = ArrayList<String>()
        var at = 0
        while (at + 8 <= b.size) {
            val size = d.getInt(at).toLong() and 0xffffffffL
            out += String(b, at + 4, 4, Charsets.ISO_8859_1)
            if (size < 8) break
            at += size.toInt()
        }
        return out
    }

    @Test fun piecesMadeByFfmpegComeOutAsOneFileWithTheSamePackets() {
        assumeTrue("ffmpeg is not on this machine", ffmpeg())
        val tmp = kotlin.io.path.createTempDirectory("m4a-whole").toFile()
        try {
            val frag = File(tmp, "frag.m4a")
            run("ffmpeg", "-v", "error", "-y", "-f", "lavfi", "-i", "sine=frequency=440:duration=7",
                "-c:a", "aac", "-b:a", "128k", "-movflags", "+frag_keyframe+empty_moov+default_base_moof",
                "-frag_duration", "1500000", "-f", "mp4", frag.path)
            val src = frag.readBytes()
            assertTrue(topBoxes(src).contains("moof"))
            val whole = wholeM4a(src)!!
            assertEquals("described first, in one piece", listOf("ftyp", "moov", "mdat"), topBoxes(whole))
            val out = File(tmp, "whole.m4a").apply { writeBytes(whole) }
            fun md5(path: String) = run("ffmpeg", "-v", "error", "-i", path, "-map", "0:a", "-c", "copy", "-f", "md5", "-")
            assertEquals("the very same packets, nothing re-encoded", md5(frag.path), md5(out.path))
            val ref = File(tmp, "ffmpeg.m4a").path
            run("ffmpeg", "-v", "error", "-y", "-i", frag.path, "-c", "copy", "-f", "mp4", ref)
            fun decoded(path: String) = run("ffmpeg", "-v", "error", "-i", path, "-f", "md5", "-")
            assertEquals("not one sample different from what ffmpeg makes of it", decoded(ref), decoded(out.path))
            assertNull("a whole file is left alone", wholeM4a(whole))
        } finally { tmp.deleteRecursively() }
    }

    @Test fun notAnM4aOrABrokenOneIsLeftAlone() {
        assertNull(wholeM4a(ByteArray(100) { 7 }))
        val lies = ByteBuffer.allocate(16).putInt(9999).put("moov".toByteArray()).array()
        assertNull(wholeM4a(lies))
    }

    @Test fun thePhoneGoesToYoutubeOn443AndNowhereElse() {
        assertTrue(exitMayReach("www.youtube.com", 443))
        assertTrue(exitMayReach("rr3---sn-4g5e6nsz.googlevideo.com", 443))
        assertTrue(exitMayReach("YOUTUBE.COM", 443))
        assertFalse(exitMayReach("www.youtube.com", 80))
        assertFalse(exitMayReach("evilyoutube.com", 443))
        assertFalse(exitMayReach("youtube.com.evil.net", 443))
        assertFalse(exitMayReach("142.250.1.1", 443))
        assertFalse(exitMayReach("a..youtube.com", 443))
        assertEquals("wss://house.example/internal/exit", exitUrlFor("https://house.example/"))
        assertEquals("ws://127.0.0.1:8770/internal/exit", exitUrlFor("http://127.0.0.1:8770"))
    }

    /** A pretend house: the frames it hears, and a way to speak. */
    private class House : WebSocketListener() {
        val heard = CopyOnWriteArrayList<ByteArray>()
        @Volatile var ws: WebSocket? = null
        @Volatile var auth: String? = null
        override fun onOpen(webSocket: WebSocket, response: Response) { ws = webSocket }
        override fun onMessage(webSocket: WebSocket, bytes: ByteString) { heard += bytes.toByteArray() }
        override fun onClosing(webSocket: WebSocket, code: Int, reason: String) { webSocket.close(1000, null) }
        fun frames() = heard.map { Triple(it[0].toInt(), ByteBuffer.wrap(it).getInt(1), it.copyOfRange(5, it.size)) }
        fun send(kind: Int, sid: Int, payload: ByteArray = ByteArray(0)) { ws!!.send(exitFrame(kind, sid, payload)) }
        fun waitFor(what: String, cond: () -> Boolean) {
            repeat(500) { if (cond()) return; Thread.sleep(10) }
            throw AssertionError("never heard $what")
        }
    }

    @Test fun theTunnelCarriesYoutubesBytesInsideTheWindow() {
        val house = House()
        val server = MockWebServer()
        server.enqueue(MockResponse.Builder().webSocketUpgrade(house).build())
        server.start()
        // Stands in for YouTube: "GET n\n" answers n bytes.
        val youtube = ServerSocket(0)
        thread(isDaemon = true) {
            youtube.accept().use { c ->
                val line = StringBuilder()
                while (true) { val b = c.getInputStream().read(); if (b < 0 || b == '\n'.code) break; line.append(b.toChar()) }
                val n = line.split(" ")[1].toInt()
                c.getOutputStream().write(ByteArray(n) { (it % 251).toByte() }); c.getOutputStream().flush()
            }
        }
        val scope = CoroutineScope(SupervisorJob() + Dispatchers.IO)
        val pulls = CopyOnWriteArrayList<String>()
        val tunnel = ExitTunnel(OkHttpClient(), url = { server.url("/internal/exit").toString().replace("http", "ws") },
            token = { "secret" }, hello = { buildJsonObject { put("network", "wifi"); put("pulls", 1) } },
            onPull = { pulls += it.toString() }, scope = scope,
            connect = { _, _ -> Socket("127.0.0.1", youtube.localPort) })
        try {
            tunnel.start()
            house.waitFor("the hello") { house.frames().any { it.first == ExitFrame.HELLO } }
            assertEquals("Bearer secret", server.takeRequest().headers["Authorization"])
            assertTrue(house.frames().first { it.first == ExitFrame.HELLO }.third.decodeToString().contains("\"pulls\":1"))

            // Somewhere that is not YouTube is turned down without a connection being made.
            house.send(ExitFrame.OPEN, 9, ByteBuffer.allocate(2).putShort(443).array() + "example.com".toByteArray())
            house.waitFor("the refusal") { house.frames().any { it.first == ExitFrame.REFUSED && it.second == 9 } }

            val n = 700_000
            house.send(ExitFrame.OPEN, 1, ByteBuffer.allocate(2).putShort(443).array() + "rr1---sn.googlevideo.com".toByteArray())
            house.waitFor("opened") { house.frames().any { it.first == ExitFrame.OPENED && it.second == 1 } }
            house.send(ExitFrame.DATA, 1, "GET $n\n".toByteArray())
            house.waitFor("the credit for what went to YouTube") { house.frames().any { it.first == ExitFrame.CREDIT && it.second == 1 } }

            fun got() = house.frames().filter { it.first == ExitFrame.DATA && it.second == 1 }.sumOf { it.third.size }
            house.waitFor("a window's worth") { got() >= EXIT_WINDOW }
            Thread.sleep(200)
            assertTrue("no more than a window before the house says it arrived", got() <= EXIT_WINDOW + 64 * 1024)
            // The house acknowledges as it goes; everything arrives, in order, then the close.
            var acked = 0
            house.waitFor("all of it") {
                val g = got()
                if (g > acked) { house.send(ExitFrame.CREDIT, 1, ByteBuffer.allocate(4).putInt(g - acked).array()); acked = g }
                g >= n
            }
            val all = house.frames().filter { it.first == ExitFrame.DATA && it.second == 1 }.flatMap { it.third.toList() }
            assertArrayEquals(ByteArray(n) { (it % 251).toByte() }, all.toByteArray())
            house.waitFor("the close") { house.frames().any { it.first == ExitFrame.CLOSE && it.second == 1 } }

            // A song for the phone to fetch itself is handed on.
            house.send(ExitFrame.PULL, 0, """{"job":5,"track":42,"url":"https://rr1---sn.googlevideo.com/x"}""".toByteArray())
            house.waitFor("the pull") { pulls.isNotEmpty() }
            assertTrue(pulls.single().contains("\"track\":42"))
        } finally {
            tunnel.stop()
            house.ws?.close(1000, null)
            scope.cancel()
            server.close()
            youtube.close()
        }
    }
}
