@file:androidx.annotation.OptIn(androidx.media3.common.util.UnstableApi::class)

package dance.duckduck.wetowl.player

import android.net.Uri
import androidx.media3.datasource.DataSource
import androidx.media3.datasource.DataSpec
import androidx.media3.datasource.TransferListener

/**
 * One way in for the player, which reads each song where its cache key says: the songs
 * kept on the phone, the songs kept from streaming, or straight from the house. Picked
 * when the song is opened, so a setting changed mid-queue counts from the next song on.
 */
class ByKey(private val pick: (String?) -> DataSource.Factory) : DataSource.Factory {
    override fun createDataSource(): DataSource = object : DataSource {
        private val listeners = mutableListOf<TransferListener>()
        private var on: DataSource? = null

        override fun addTransferListener(listener: TransferListener) { listeners += listener }

        override fun open(dataSpec: DataSpec): Long {
            val source = pick(dataSpec.key).createDataSource()
            listeners.forEach(source::addTransferListener)
            on = source
            return source.open(dataSpec)
        }

        override fun read(buffer: ByteArray, offset: Int, length: Int): Int =
            (on ?: throw java.io.IOException("read before open")).read(buffer, offset, length)

        override fun getUri(): Uri? = on?.uri

        override fun getResponseHeaders(): Map<String, List<String>> = on?.responseHeaders ?: emptyMap()

        override fun close() {
            val source = on
            on = null
            source?.close()
        }
    }
}
