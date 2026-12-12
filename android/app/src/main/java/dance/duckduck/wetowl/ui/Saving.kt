package dance.duckduck.wetowl.ui

import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.content.IntentFilter
import android.os.PowerManager
import android.provider.Settings
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.platform.LocalContext
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.compose.LocalLifecycleOwner
import kotlinx.coroutines.flow.first

/**
 * Whether decorative motion should keep still: the phone is in Battery Saver, or somebody
 * has turned animations off in the system's settings.
 *
 * The turning record, the travelling squiggle and the dancing bars all redraw the screen
 * at its full rate for as long as a song plays. That is the first thing worth giving up
 * when the phone is short of power, and what "remove animations" is asking for anyway.
 * Follows Battery Saver as it is switched on and off.
 */
@Composable
fun rememberStillness(): Boolean {
    val context = LocalContext.current
    val power = remember(context) { context.getSystemService(Context.POWER_SERVICE) as? PowerManager }
    fun saving() = power?.isPowerSaveMode == true
    var still by remember { mutableStateOf(saving() || animationsOff(context)) }
    DisposableEffect(context) {
        val receiver = object : BroadcastReceiver() {
            override fun onReceive(c: Context?, i: Intent?) { still = saving() || animationsOff(context) }
        }
        // Sent by the system alone, so no export flag is needed to hear it.
        context.registerReceiver(receiver, IntentFilter(PowerManager.ACTION_POWER_SAVE_MODE_CHANGED))
        onDispose { runCatching { context.unregisterReceiver(receiver) } }
    }
    return still
}

private fun animationsOff(context: Context): Boolean =
    runCatching { Settings.Global.getFloat(context.contentResolver, Settings.Global.ANIMATOR_DURATION_SCALE, 1f) == 0f }
        .getOrDefault(false)

/**
 * Waits, inside a screen's own refresh loop, until the screen is in front of somebody.
 *
 * A LaunchedEffect keeps running when the app goes into the background — the screen is
 * still composed, only not drawn — so a page that reads the house every few seconds went
 * on doing it from a pocket, each one a request and a radio wake-up for nobody. Call
 * this before each read: in front it returns at once; behind, it waits until the app is
 * back.
 */
@Composable
fun rememberInFront(): suspend () -> Unit {
    val lifecycle = LocalLifecycleOwner.current.lifecycle
    return remember(lifecycle) {
        { lifecycle.currentStateFlow.first { it.isAtLeast(Lifecycle.State.STARTED) } }
    }
}
