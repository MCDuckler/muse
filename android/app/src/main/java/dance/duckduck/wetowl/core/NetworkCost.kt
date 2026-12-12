package dance.duckduck.wetowl.core

import android.content.Context
import android.net.ConnectivityManager
import android.net.Network
import android.net.NetworkCapabilities
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow

/** The settings for how much data the app may spend, as they are kept in [Prefs]. */
object DataPrefs {
    /** "normal", "mobile" (the lighter copy on a data plan: the default) or "always". */
    const val SAVER = "data_saver"
    const val SAVER_DEFAULT = "mobile"
    /** Songs kept on the phone come down on Wi-Fi only. */
    const val WIFI_ONLY = "wifi_only_downloads"
    /** What was streamed is kept, so playing it again costs nothing. */
    const val KEEP_STREAMED = "keep_streamed"
}

/** Whether a song streamed now should be the house's lighter copy. */
fun saverNow(choice: String, metered: Boolean) = choice == "always" || (choice == "mobile" && metered)

/**
 * Whether the connection costs money: a data plan, a phone's hotspot. Android says so
 * itself (NOT_METERED), which a guess from the network's kind would only get wrong.
 */
class NetworkCost(context: Context) {
    private val connectivity = context.getSystemService(ConnectivityManager::class.java)
    private val _metered = MutableStateFlow(runCatching { connectivity?.isActiveNetworkMetered ?: false }.getOrDefault(false))
    val metered: StateFlow<Boolean> = _metered

    init {
        runCatching {
            connectivity?.registerDefaultNetworkCallback(object : ConnectivityManager.NetworkCallback() {
                override fun onCapabilitiesChanged(n: Network, caps: NetworkCapabilities) {
                    _metered.value = !caps.hasCapability(NetworkCapabilities.NET_CAPABILITY_NOT_METERED)
                }
                override fun onLost(n: Network) {
                    _metered.value = runCatching { connectivity.isActiveNetworkMetered }.getOrDefault(false)
                }
            })
        }
    }
}
