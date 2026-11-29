package dance.duckduck.wetowl.door

import java.io.ByteArrayOutputStream
import java.nio.ByteBuffer

/*
 * One plain m4a out of a fragmented one: what yt-dlp's FixupM4a does with ffmpeg, done
 * without it, so the phone plays a song YouTube sends in pieces with a duration and a
 * working seek. The samples are gathered into one mdat and described once, in a moov in
 * front; nothing is re-encoded. Only one audio track, no composition offsets: anything
 * else answers null and the caller keeps the file as it came.
 *
 * A port of app/lib/src/worker/m4a_whole.dart; the two should agree.
 */

private class Box(val type: String, val start: Int, val header: Int, val end: Int) {
    val body: Int get() = start + header
}

private fun ByteBuffer.u32(at: Int): Long = getInt(at).toLong() and 0xffffffffL

private fun boxes(d: ByteBuffer, from: Int, to: Int): List<Box> {
    val out = ArrayList<Box>()
    var at = from
    while (at + 8 <= to) {
        var size = d.u32(at)
        val type = String(ByteArray(4) { d.get(at + 4 + it) }, Charsets.ISO_8859_1)
        var header = 8
        if (size == 1L) {
            if (at + 16 > to) break
            size = d.getLong(at + 8)
            header = 16
        } else if (size == 0L) {
            size = (to - at).toLong()
        }
        if (size < header || at + size > to) break
        out += Box(type, at, header, (at + size).toInt())
        at += size.toInt()
    }
    return out
}

private fun List<Box>.first(type: String): Box? = firstOrNull { it.type == type }

private fun u32(v: Long): ByteArray = ByteBuffer.allocate(4).putInt(v.toInt()).array()

private fun box(type: String, parts: List<ByteArray>): ByteArray {
    val o = ByteArrayOutputStream()
    o.write(u32(8L + parts.sumOf { it.size }))
    o.write(type.toByteArray(Charsets.ISO_8859_1))
    parts.forEach { o.write(it) }
    return o.toByteArray()
}

private fun full(type: String, version: Int, flags: Int, parts: List<ByteArray>): ByteArray =
    box(type, listOf(u32(((version shl 24) or flags).toLong())) + parts)

private fun bytes(src: ByteArray, b: Box): ByteArray = src.copyOfRange(b.start, b.end)

private class Chunk(val start: Int, val length: Int, val samples: Int)

/** The plain m4a, or null when [src] is not a fragmented one this understands. */
fun wholeM4a(src: ByteArray): ByteArray? = try {
    whole(src)
} catch (e: IndexOutOfBoundsException) {
    null // a box claiming more than is there
}

private fun whole(src: ByteArray): ByteArray? {
    val d = ByteBuffer.wrap(src)
    val top = boxes(d, 0, src.size)
    val moov = top.first("moov") ?: return null
    if (top.first("moof") == null) return null

    val inMoov = boxes(d, moov.body, moov.end)
    val mvhd = inMoov.first("mvhd") ?: return null
    val traks = inMoov.filter { it.type == "trak" }
    if (traks.size != 1) return null
    val trak = traks.single()
    val inTrak = boxes(d, trak.body, trak.end)
    val tkhd = inTrak.first("tkhd") ?: return null
    val mdia = inTrak.first("mdia") ?: return null
    val inMdia = boxes(d, mdia.body, mdia.end)
    val mdhd = inMdia.first("mdhd") ?: return null
    val minf = inMdia.first("minf") ?: return null
    val inMinf = boxes(d, minf.body, minf.end)
    val stbl = inMinf.first("stbl") ?: return null
    val stsd = boxes(d, stbl.body, stbl.end).first("stsd") ?: return null

    // The defaults a fragment may lean on.
    var trexDuration = 0L
    var trexSize = 0L
    inMoov.first("mvex")?.let { mvex ->
        boxes(d, mvex.body, mvex.end).first("trex")?.let { trex ->
            trexDuration = d.u32(trex.body + 12)
            trexSize = d.u32(trex.body + 16)
        }
    }

    val sizes = ArrayList<Long>()
    val durations = ArrayList<Long>()
    val chunks = ArrayList<Chunk>()
    for (moof in top.filter { it.type == "moof" }) {
        val trafs = boxes(d, moof.body, moof.end).filter { it.type == "traf" }
        if (trafs.size != 1) return null
        val inTraf = boxes(d, trafs.single().body, trafs.single().end)
        val tfhd = inTraf.first("tfhd") ?: return null
        val tf = d.u32(tfhd.body) and 0xffffff
        var at = tfhd.body + 8 // past version+flags and track_ID
        var base = moof.start.toLong() // default-base-is-moof, or no base given at all
        if (tf and 0x1 != 0L) { base = d.getLong(at); at += 8 }
        if (tf and 0x2 != 0L) at += 4
        var defDuration = trexDuration
        var defSize = trexSize
        if (tf and 0x8 != 0L) { defDuration = d.u32(at); at += 4 }
        if (tf and 0x10 != 0L) { defSize = d.u32(at); at += 4 }
        var next = base // where a run with no offset of its own starts
        for (trun in inTraf.filter { it.type == "trun" }) {
            val rf = d.u32(trun.body) and 0xffffff
            val count = d.u32(trun.body + 4)
            var p = trun.body + 8
            var dataAt = next
            if (rf and 0x1 != 0L) { dataAt = base + d.getInt(p); p += 4 }
            if (rf and 0x4 != 0L) p += 4
            var length = 0L
            for (i in 0 until count) {
                var duration = defDuration
                var size = defSize
                if (rf and 0x100 != 0L) { duration = d.u32(p); p += 4 }
                if (rf and 0x200 != 0L) { size = d.u32(p); p += 4 }
                if (rf and 0x400 != 0L) p += 4
                if (rf and 0x800 != 0L) {
                    if (d.u32(p) != 0L) return null // reordered samples: not audio's
                    p += 4
                }
                durations += duration
                sizes += size
                length += size
            }
            if (count == 0L) continue
            if (dataAt + length > src.size) return null
            chunks += Chunk(dataAt.toInt(), length.toInt(), count.toInt())
            next = dataAt + length
        }
    }
    if (sizes.isEmpty()) return null

    val total = durations.sum()
    val mediaScale = timescale(d, mdhd)
    val movieScale = timescale(d, mvhd)
    val movieTotal = if (mediaScale == 0L) 0L else Math.round(total.toDouble() * movieScale / mediaScale)

    // The samples' table, once.
    val stts = ArrayList<Long>()
    var i = 0
    while (i < durations.size) {
        var j = i
        while (j < durations.size && durations[j] == durations[i]) j++
        stts += (j - i).toLong(); stts += durations[i]
        i = j
    }
    val sttsBox = full("stts", 0, 0, listOf(u32((stts.size / 2).toLong())) + stts.map(::u32))
    val sameSize = sizes.all { it == sizes.first() }
    val stszBox = full("stsz", 0, 0, listOf(u32(if (sameSize) sizes.first() else 0L), u32(sizes.size.toLong())) +
        (if (sameSize) emptyList() else sizes.map(::u32)))
    val stsc = ArrayList<Long>()
    for (c in chunks.indices) {
        if (c == 0 || chunks[c].samples != chunks[c - 1].samples) {
            stsc += (c + 1).toLong(); stsc += chunks[c].samples.toLong(); stsc += 1L
        }
    }
    val stscBox = full("stsc", 0, 0, listOf(u32((stsc.size / 3).toLong())) + stsc.map(::u32))

    val ascii = { s: String -> s.toByteArray(Charsets.ISO_8859_1) }
    val ftyp = box("ftyp", listOf(ascii("M4A "), u32(0x200), ascii("M4A "), ascii("isom"), ascii("iso2"), ascii("mp41")))

    fun moovWith(offsets: List<Long>): ByteArray {
        val stco = full("stco", 0, 0, listOf(u32(offsets.size.toLong())) + offsets.map(::u32))
        val newStbl = box("stbl", listOf(bytes(src, stsd), sttsBox, stscBox, stszBox, stco))
        val newMinf = box("minf", inMinf.map { if (it.type == "stbl") newStbl else bytes(src, it) })
        val newMdia = box("mdia", inMdia.map {
            when (it.type) {
                "mdhd" -> withDuration(src, it, total, durationAt(d, it, "mdhd"))
                "minf" -> newMinf
                else -> bytes(src, it)
            }
        })
        val newTrak = box("trak", inTrak.map {
            when (it.type) {
                "tkhd" -> withDuration(src, it, movieTotal, durationAt(d, it, "tkhd"))
                "mdia" -> newMdia
                "edts" -> edits(src, d, it, total, movieScale, mediaScale)
                else -> bytes(src, it)
            }
        })
        return box("moov", inMoov.filter { it.type != "mvex" }.map {
            when (it.type) {
                "mvhd" -> withDuration(src, it, movieTotal, durationAt(d, it, "mvhd"))
                "trak" -> newTrak
                else -> bytes(src, it)
            }
        })
    }

    val dataLength = chunks.sumOf { it.length.toLong() }
    if (ftyp.size + dataLength > 0xffffffffL - (1L shl 20)) return null // stco is 32 bits
    val sized = moovWith(List(chunks.size) { 0L })
    val dataStart = ftyp.size + sized.size + 8L
    val offsets = ArrayList<Long>()
    var pos = dataStart
    for (c in chunks) { offsets += pos; pos += c.length }
    val newMoov = moovWith(offsets)
    check(newMoov.size == sized.size)

    val out = ByteArrayOutputStream((ftyp.size + newMoov.size + 8 + dataLength).toInt())
    out.write(ftyp)
    out.write(newMoov)
    out.write(u32(8 + dataLength))
    out.write(ascii("mdat"))
    for (c in chunks) out.write(src, c.start, c.length)
    return out.toByteArray()
}

/** mvhd and mdhd: version, then two times, then the timescale. */
private fun timescale(d: ByteBuffer, b: Box): Long {
    val v = d.get(b.body).toInt() and 0xff
    return d.u32(b.body + if (v == 1) 20 else 12)
}

/** Where the duration sits in mvhd, mdhd or tkhd (from the box's start), and how wide it is. */
private fun durationAt(d: ByteBuffer, b: Box, type: String): Pair<Int, Int> {
    val v = d.get(b.body).toInt() and 0xff
    val base = b.body - b.start
    return when (type) {
        "mvhd", "mdhd" -> if (v == 1) (base + 24) to 8 else (base + 16) to 4
        else -> if (v == 1) (base + 28) to 8 else (base + 20) to 4
    }
}

private fun withDuration(src: ByteArray, b: Box, duration: Long, at: Pair<Int, Int>): ByteArray {
    val copy = bytes(src, b)
    val view = ByteBuffer.wrap(copy)
    if (at.second == 8) view.putLong(at.first, duration)
    else view.putInt(at.first, duration.coerceAtMost(0xffffffffL).toInt())
    return copy
}

/** An edit list may say "the whole thing" with a length of zero, which in a plain file means nothing. */
private fun edits(src: ByteArray, d: ByteBuffer, edts: Box, mediaTotal: Long, movieScale: Long, mediaScale: Long): ByteArray {
    val elst = boxes(d, edts.body, edts.end).first("elst") ?: return bytes(src, edts)
    val v = d.get(elst.body).toInt() and 0xff
    val count = d.u32(elst.body + 4)
    if (count != 1L) return bytes(src, edts)
    val at = elst.body + 8
    val segment = if (v == 1) d.getLong(at) else d.u32(at)
    if (segment != 0L) return bytes(src, edts)
    val mediaTime = if (v == 1) d.getLong(at + 8) else d.getInt(at + 4).toLong()
    val copy = bytes(src, edts)
    val view = ByteBuffer.wrap(copy)
    val where = at - edts.start
    // Rounded up: the movie's clock is coarser than the sound's.
    val played = mediaTotal - mediaTime.coerceAtLeast(0)
    val length = if (played <= 0 || mediaScale == 0L) 0L
        else Math.ceil(played.toDouble() * movieScale / mediaScale).toLong()
    if (v == 1) view.putLong(where, length) else view.putInt(where, length.toInt())
    return copy
}
