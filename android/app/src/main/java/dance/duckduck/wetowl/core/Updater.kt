package dance.duckduck.wetowl.core

import android.content.Context
import android.content.Intent
import android.net.Uri
import android.os.Build
import androidx.core.content.FileProvider
import dance.duckduck.wetowl.BuildConfig
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import okhttp3.Request
import java.io.File
import java.io.IOException

/**
 * Keeping the app up to date by itself: it asks the house whether there is a newer build,
 * fetches it in the background, and then has it ready to install. Android does not let an
 * ordinary app install anything without a person saying yes, so the last step is one tap
 * on Install and one on the system's own dialog; everything before it happens unasked.
 * The system checks the signature before installing, which is the check that matters.
 */
class Updater(private val context: Context, private val api: Api, private val scope: CoroutineScope,
              private val log: (String) -> Unit = {}) {
    /** A newer build the house has, and once it is fetched, the file. */
    val available = MutableStateFlow<Update?>(null)
    val ready = MutableStateFlow<File?>(null)
    /** How much of it is here, 0 to 1, while it is being fetched. */
    val progress = MutableStateFlow<Float?>(null)
    val checked = MutableStateFlow(false)
    /** Why the last check got no answer; null when it did. */
    val failed = MutableStateFlow<String?>(null)

    private val dir = File(context.cacheDir, "updates")
    private var job: Job? = null

    fun check() {
        if (job?.isActive == true) return
        job = scope.launch {
            val u = try {
                api.checkUpdate(BuildConfig.VERSION_CODE)
            } catch (e: Exception) {
                if (e is kotlinx.coroutines.CancellationException) throw e
                // What was found before stays found; it is only not known whether there is more.
                failed.value = e.message ?: "no answer"
                checked.value = true
                log("update check failed: ${e.message}")
                return@launch
            }
            failed.value = null
            checked.value = true
            available.value = u
            if (u == null) { ready.value = null; dir.listFiles()?.forEach { it.delete() }; return@launch }
            runCatching { fetch(u) }.onFailure { log("update not fetched: ${it.message}"); progress.value = null }
        }
    }

    private suspend fun fetch(u: Update) = withContext(Dispatchers.IO) {
        val file = File(dir, "wetowl-${u.versionCode}.apk")
        if (file.exists() && file.length() > 0 && (u.bytes == null || file.length() == u.bytes)) {
            ready.value = file; return@withContext
        }
        dir.mkdirs()
        dir.listFiles()?.forEach { it.delete() }
        val part = File(dir, file.name + ".part")
        progress.value = 0f
        api.http.newCall(Request.Builder().url(u.url).build()).execute().use { r ->
            if (!r.isSuccessful) throw IOException("the house said ${r.code}")
            val total = r.body.contentLength().takeIf { it > 0 } ?: u.bytes ?: -1L
            r.body.byteStream().use { input ->
                part.outputStream().use { out ->
                    val buf = ByteArray(64 * 1024)
                    var got = 0L
                    while (true) {
                        val n = input.read(buf)
                        if (n < 0) break
                        out.write(buf, 0, n)
                        got += n
                        if (total > 0) progress.value = (got.toFloat() / total).coerceIn(0f, 1f)
                    }
                }
            }
        }
        if (u.bytes != null && part.length() != u.bytes) { part.delete(); throw IOException("only part of it came") }
        if (!part.renameTo(file)) throw IOException("could not keep it")
        progress.value = null
        ready.value = file
        log("update ${u.versionName} fetched, ready to install")
    }

    /** Whether Android lets this app ask to install at all; if not, where to say yes to that. */
    fun mayInstall(): Boolean = if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.O)
        context.packageManager.canRequestPackageInstalls() else true

    /** The system's installer, on the fetched build — or first, the setting that allows asking. */
    fun install(from: Context) {
        val file = ready.value ?: return
        if (!mayInstall()) {
            from.startActivity(Intent(android.provider.Settings.ACTION_MANAGE_UNKNOWN_APP_SOURCES,
                Uri.parse("package:${context.packageName}")).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK))
            return
        }
        val uri = FileProvider.getUriForFile(context, "${context.packageName}.files", file)
        from.startActivity(Intent(Intent.ACTION_VIEW).setDataAndType(uri, "application/vnd.android.package-archive")
            .addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK))
    }
}
