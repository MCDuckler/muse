package dance.duckduck.wetowl

import android.app.Application
import coil3.ImageLoader
import coil3.PlatformContext
import coil3.SingletonImageLoader
import coil3.network.okhttp.OkHttpNetworkFetcherFactory
import coil3.request.crossfade

class WetOwlApp : Application(), SingletonImageLoader.Factory {
    lateinit var store: Store
        private set

    override fun onCreate() {
        super.onCreate()
        // If the app does close on its own, what happened is kept for next time: the error,
        // where it was, and what the player did just before.
        val before = Thread.getDefaultUncaughtExceptionHandler()
        Thread.setDefaultUncaughtExceptionHandler { thread, e ->
            runCatching {
                val log = if (::store.isInitialized) store.playback.log.value.takeLast(80) else emptyList()
                java.io.File(filesDir, CRASH_FILE).writeText(buildString {
                    appendLine("WetOwl closed at ${java.time.OffsetDateTime.now()}")
                    appendLine("build ${BuildConfig.VERSION_NAME} (${BuildConfig.VERSION_CODE}) ${BuildConfig.BUILD_STAMP}")
                    appendLine("Android ${android.os.Build.VERSION.RELEASE} · ${android.os.Build.MANUFACTURER} ${android.os.Build.MODEL}")
                    appendLine("thread ${thread.name}")
                    appendLine()
                    appendLine(e.stackTraceToString())
                    appendLine("--- what the player did last ---")
                    log.forEach { appendLine(it) }
                })
            }
            before?.uncaughtException(thread, e)
        }
        store = Store(this)
        if (store.user.value != null) store.start()
    }

    /** Covers come from the house and need its sign-in: the same client as everything. */
    override fun newImageLoader(context: PlatformContext): ImageLoader =
        ImageLoader.Builder(context)
            .components { add(OkHttpNetworkFetcherFactory(callFactory = { store.api.http })) }
            .crossfade(180)
            .build()
}

/** Where the last crash is written. */
const val CRASH_FILE = "crash.txt"
