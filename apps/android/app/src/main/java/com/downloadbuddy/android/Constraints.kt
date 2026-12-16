package com.downloadbuddy.android

import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.content.IntentFilter
import android.net.ConnectivityManager
import android.net.Network
import android.net.NetworkCapabilities
import android.os.BatteryManager
import androidx.core.content.ContextCompat
import com.downloadbuddy.android.ffi.BuddyEngine
import org.json.JSONArray

/** Wi-Fi only and charging only: tells the engine when to hold everything. */
class Constraints(private val app: BuddyApp) {
    private var engine: BuddyEngine? = null
    var online = true
        private set
    var unmetered = true
        private set
    private var charging = true
    private var hold: String? = null

    /** The hold to create the engine with; `start` follows once it exists. */
    @Synchronized
    fun initialHold(connectivity: ConnectivityManager): String? {
        read(connectivity.getNetworkCapabilities(connectivity.activeNetwork))
        charging = app.getSystemService(BatteryManager::class.java).isCharging
        hold = reason()
        return hold
    }

    fun start(engine: BuddyEngine, connectivity: ConnectivityManager) {
        this.engine = engine
        apply()
        connectivity.registerDefaultNetworkCallback(object : ConnectivityManager.NetworkCallback() {
            override fun onCapabilitiesChanged(network: Network, networkCapabilities: NetworkCapabilities) =
                update(networkCapabilities)

            override fun onLost(network: Network) = update(null)
        })
        val power = IntentFilter().apply {
            addAction(Intent.ACTION_POWER_CONNECTED)
            addAction(Intent.ACTION_POWER_DISCONNECTED)
        }
        ContextCompat.registerReceiver(app, object : BroadcastReceiver() {
            override fun onReceive(context: Context, intent: Intent) {
                synchronized(this@Constraints) {
                    charging = intent.action == Intent.ACTION_POWER_CONNECTED
                    apply()
                }
            }
        }, power, ContextCompat.RECEIVER_NOT_EXPORTED)
    }

    private fun read(caps: NetworkCapabilities?) {
        online = caps?.hasCapability(NetworkCapabilities.NET_CAPABILITY_INTERNET) == true
        unmetered = caps?.hasCapability(NetworkCapabilities.NET_CAPABILITY_NOT_METERED) == true
    }

    @Synchronized
    private fun update(caps: NetworkCapabilities?) {
        val before = online to unmetered
        read(caps)
        if (before != online to unmetered) apply()
    }

    private fun reason() = when {
        app.prefs.chargingOnly && !charging -> "charging"
        app.prefs.wifiOnly && !unmetered -> "wifi"
        else -> null
    }

    /** Also called after a settings change. */
    @Synchronized
    fun apply() {
        val engine = engine ?: return
        val reason = reason()
        runCatching {
            if (reason != hold) {
                engine.setHold(reason)
                hold = reason
            }
            engine.networkChanged(online)
        }
        applyWifiOnly()
    }

    /** Downloads marked "Wi-Fi only" one by one: paused on mobile data, resumed on Wi-Fi. */
    @Synchronized
    fun applyWifiOnly() {
        val engine = engine ?: return
        val prefs = app.prefs
        runCatching {
            if (unmetered) {
                val paused = prefs.autoPaused.toList()
                if (paused.isNotEmpty()) {
                    prefs.autoPaused = emptySet()
                    engine.resume(paused)
                }
            } else if (prefs.wifiIds.isNotEmpty()) {
                // Asked of the engine: the screen's copy may be a moment behind.
                val mine = JSONArray(engine.list()).objects().map { download(it) }.filter { it.id in prefs.wifiIds }
                // A finished torrent would go on uploading.
                val seeding = mine.filter { it.seeding != null }.map { it.id }
                if (seeding.isNotEmpty()) engine.stopSeeding(seeding)
                val pause = mine.filter { it.busy && !it.done }.map { it.id }
                if (pause.isNotEmpty()) {
                    prefs.autoPaused = prefs.autoPaused + pause
                    engine.pause(pause)
                }
            }
        }
    }
}
