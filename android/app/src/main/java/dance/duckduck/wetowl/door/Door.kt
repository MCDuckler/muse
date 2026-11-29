package dance.duckduck.wetowl.door

import android.content.Context
import android.net.ConnectivityManager
import android.net.Network
import android.net.NetworkCapabilities
import androidx.lifecycle.DefaultLifecycleObserver
import androidx.lifecycle.LifecycleOwner
import androidx.lifecycle.ProcessLifecycleOwner
import dance.duckduck.wetowl.BuildConfig
import dance.duckduck.wetowl.core.Api
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Job
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.launch
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.buildJsonObject
import kotlinx.serialization.json.put
import java.io.File

/**
 * This phone opening the door to YouTube for the songs its person is about to play.
 *
 * Open while somebody is signed in, it is switched on, and the app is either on the screen
 * or playing. Away from the screen and quiet, it shuts after a minute. Nothing has to ask
 * it to fetch: the player tells the house what is coming up, and the house takes those
 * songs through this phone's door while it is open — or tells the phone to fetch one
 * itself ([DoorPuller]), and the song plays from here the moment it lands.
 *
 * A port of app/lib/src/worker/door_here_io.dart.
 */
class Door(
    context: Context,
    private val api: Api,
    private val scope: CoroutineScope,
    /** A song fetched here has landed: the player takes it if it is waiting on it. */
    private val onArrived: (track: Int, file: File) -> Unit,
    private val log: (String) -> Unit = {},
) {
    private val prefs = context.getSharedPreferences("door", Context.MODE_PRIVATE)
    private val connectivity = context.getSystemService(ConnectivityManager::class.java)

    /** Fetch songs through this phone at all. */
    val on = MutableStateFlow(prefs.getBoolean("on", true))
    /** And let them come through the phone's own data, not only over Wi-Fi. */
    val mobileData = MutableStateFlow(prefs.getBoolean("mobileData", true))
    /** wifi, cellular, ethernet, none or unknown: said to the server with every hello. */
    val network = MutableStateFlow("unknown")

    val puller = DoorPuller(api, File(context.filesDir, "pulled"), onArrived, log)
    val tunnel = ExitTunnel(api.http, url = { exitUrlFor(api.base) }, token = { api.token },
        hello = ::hello, onPull = ::pull, scope = scope, log = log)
    val state: StateFlow<ExitTunnel.State> get() = tunnel.state

    private var inFront = false
    private var playing = false
    private var signedIn = false
    private var shutting: Job? = null
    /** The token the server last turned away: not offered again until it changes. */
    private var turnedAway: String? = null

    init {
        scope.launch(kotlinx.coroutines.Dispatchers.IO) { puller.tidy() }
        network.value = sniff()
        runCatching {
            connectivity?.registerDefaultNetworkCallback(object : ConnectivityManager.NetworkCallback() {
                override fun onCapabilitiesChanged(n: Network, caps: NetworkCapabilities) = networkChanged(named(caps))
                override fun onLost(n: Network) = networkChanged(sniff())
            })
        }
        ProcessLifecycleOwner.get().lifecycle.addObserver(object : DefaultLifecycleObserver {
            override fun onStart(owner: LifecycleOwner) { inFront = true; consider() }
            override fun onStop(owner: LifecycleOwner) { inFront = false; consider() }
        })
        scope.launch {
            tunnel.state.collect { if (it == ExitTunnel.State.REFUSED) turnedAway = api.token }
        }
    }

    /** What this phone tells the server about itself. */
    fun hello(): JsonObject = buildJsonObject {
        put("network", network.value)
        put("mobile_data", mobileData.value)
        put("platform", "android")
        put("build", BuildConfig.VERSION_NAME)
        // It fetches a song itself when told where it is.
        put("pulls", 1)
    }

    private fun pull(order: JsonObject) {
        val o = PullOrder.from(order) ?: return
        scope.launch { puller.pull(o) }
    }

    /** A song this phone fetched itself, where it is on the disk. */
    fun pulled(track: Int): File? = puller.kept[track]?.takeIf { it.exists() }

    private fun sniff(): String {
        val caps = connectivity?.let { c -> c.activeNetwork?.let(c::getNetworkCapabilities) } ?: return "none"
        return named(caps)
    }

    private fun named(caps: NetworkCapabilities): String = when {
        caps.hasTransport(NetworkCapabilities.TRANSPORT_WIFI) -> "wifi"
        caps.hasTransport(NetworkCapabilities.TRANSPORT_ETHERNET) -> "ethernet"
        caps.hasTransport(NetworkCapabilities.TRANSPORT_CELLULAR) -> "cellular"
        else -> "unknown"
    }

    private fun networkChanged(n: String) {
        if (n == network.value) return
        network.value = n
        tunnel.sayHello()
    }

    /** The player started or stopped: playing keeps the door open out of sight. */
    fun heardPlaying(now: Boolean) {
        if (now == playing) return
        playing = now
        consider()
    }

    /** Signed in or out. Signed in again, the door opens with the new token. */
    fun signedIn(yes: Boolean) {
        if (yes && signedIn && tunnel.wanted) tunnel.stop()
        signedIn = yes
        consider()
    }

    private fun consider() {
        val token = api.token
        if (!on.value || !signedIn || token == null) {
            shutting?.cancel(); shutting = null
            if (tunnel.state.value != ExitTunnel.State.OFF) tunnel.stop()
            return
        }
        if (inFront || playing) {
            shutting?.cancel(); shutting = null
            val refused = tunnel.state.value == ExitTunnel.State.REFUSED && turnedAway == token
            if (!tunnel.wanted && !refused) tunnel.start()
            return
        }
        if (tunnel.wanted && shutting == null) {
            shutting = scope.launch {
                delay(60_000)
                shutting = null
                if (!inFront && !playing) tunnel.stop()
            }
        }
    }

    fun set(on: Boolean? = null, mobileData: Boolean? = null) {
        if (on != null) {
            this.on.value = on
            prefs.edit().putBoolean("on", on).apply()
            // Switched on by hand: worth one more try even after being turned away.
            if (on) turnedAway = null
        }
        if (mobileData != null) {
            this.mobileData.value = mobileData
            prefs.edit().putBoolean("mobileData", mobileData).apply()
            tunnel.sayHello()
        }
        consider()
    }

    /** One line on what the door is doing, for Settings. */
    fun line(state: ExitTunnel.State = tunnel.state.value): String {
        if (!on.value) return "Off. Songs wait for a computer in the pool."
        return when (state) {
            ExitTunnel.State.OFF -> if (inFront || playing) "Opening…" else "Shut while WetOwl is in the background and quiet."
            ExitTunnel.State.CONNECTING -> "Opening…"
            ExitTunnel.State.OPEN -> when {
                puller.busy > 0 -> "Fetching a song right now."
                tunnel.streams > 0 -> "Asking YouTube for a song right now."
                else -> "Open. Songs you play that the house doesn't have come through here."
            }
            ExitTunnel.State.WAITING -> "Lost the server. Trying again."
            ExitTunnel.State.REFUSED -> tunnel.problem ?: "The server said no."
        }
    }
}
