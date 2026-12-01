package dance.duckduck.wetowl.ui

import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.platform.LocalContext
import coil3.SingletonImageLoader
import coil3.request.ImageRequest
import coil3.request.SuccessResult
import coil3.request.allowHardware
import coil3.toBitmap
import dance.duckduck.wetowl.Store
import dance.duckduck.wetowl.ui.theme.CoverColor
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext

/**
 * The colour of the cover of the song playing, for the theme. The last one is kept, so the
 * app opens in it rather than in a default and then changing; a song with no cover keeps
 * the colour there was.
 */
@Composable
fun rememberCoverSeed(store: Store): CoverColor.Seed? {
    val context = LocalContext.current
    val now by store.playback.now.collectAsState()
    // The same picture Now playing shows (already in the cache, so no second fetch), read small.
    val url = now.track?.let { store.api.coverUrl(it, small = false) }
    var seed by remember { mutableStateOf(CoverColor.unpack(store.prefs.string("cover_seed"))) }
    LaunchedEffect(url) {
        if (url == null) return@LaunchedEffect
        val request = ImageRequest.Builder(context).data(url).size(96).allowHardware(false).build()
        val result = SingletonImageLoader.get(context).execute(request) as? SuccessResult ?: return@LaunchedEffect
        val s = withContext(Dispatchers.Default) { runCatching { CoverColor.seed(result.image.toBitmap()) }.getOrNull() } ?: return@LaunchedEffect
        seed = s
        store.prefs.setString("cover_seed", CoverColor.pack(s))
    }
    return seed
}
