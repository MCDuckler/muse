package dev.muse.muse

import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.content.IntentFilter
import android.os.PowerManager
import io.flutter.plugin.common.EventChannel

/**
 * Whether the phone is in Battery Saver, and every time that changes.
 *
 * Somebody who turns Battery Saver on is asking every app to spend less, and the
 * cheapest thing this app can give up is the decorative motion on the player — the
 * turning record, the halftone, the pulse — which keeps the screen redrawing at its
 * full rate for as long as a song plays. The Dart side treats it the way it treats
 * "remove animations": see motion.dart.
 */
class PowerSaving(private val context: Context) : EventChannel.StreamHandler {
    private var receiver: BroadcastReceiver? = null

    private fun saving(): Boolean =
        (context.getSystemService(Context.POWER_SERVICE) as? PowerManager)
            ?.isPowerSaveMode == true

    override fun onListen(arguments: Any?, events: EventChannel.EventSink?) {
        events?.success(saving())
        val r = object : BroadcastReceiver() {
            override fun onReceive(c: Context?, i: Intent?) {
                events?.success(saving())
            }
        }
        receiver = r
        // A system broadcast, only ever sent by the system: no export flag is needed
        // for it, and registering it carries no risk of anybody else sending it.
        context.registerReceiver(r, IntentFilter(PowerManager.ACTION_POWER_SAVE_MODE_CHANGED))
    }

    override fun onCancel(arguments: Any?) {
        receiver?.let {
            try {
                context.unregisterReceiver(it)
            } catch (_: Throwable) {
            }
        }
        receiver = null
    }
}
