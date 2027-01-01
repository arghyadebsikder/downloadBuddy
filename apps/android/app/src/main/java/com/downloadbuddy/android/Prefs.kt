package com.downloadbuddy.android

import android.content.Context
import androidx.core.content.edit
import org.json.JSONArray
import org.json.JSONObject

data class Saved(val name: String, val uri: String)

/** The settings only the Android app has (the rest are the engine's settings.json). */
class Prefs(context: Context) {
    private val p = context.getSharedPreferences("buddy", Context.MODE_PRIVATE)

    var wifiOnly: Boolean
        get() = p.getBoolean("wifiOnly", false)
        set(v) = p.edit { putBoolean("wifiOnly", v) }
    var chargingOnly: Boolean
        get() = p.getBoolean("chargingOnly", false)
        set(v) = p.edit { putBoolean("chargingOnly", v) }

    /** SAF folder finished files go to; null = Downloads/DownloadBuddy. */
    var folder: String?
        get() = p.getString("folder", null)
        set(v) = p.edit { putString("folder", v) }

    var askedNotifications: Boolean
        get() = p.getBoolean("askedNotifications", false)
        set(v) = p.edit { putBoolean("askedNotifications", v) }

    /** Something was unfinished when we last looked: after a reboot there is work to do. */
    var pending: Boolean
        get() = p.getBoolean("pending", false)
        set(v) = p.edit { putBoolean("pending", v) }

    var ytdlpChecked: Long
        get() = p.getLong("ytdlpChecked", 0)
        set(v) = p.edit { putLong("ytdlpChecked", v) }

    /** When we last learned there was no newer version of the app. */
    var updateChecked: Long
        get() = p.getLong("updateChecked", 0)
        set(v) = p.edit { putLong("updateChecked", v) }

    // ----- Wi-Fi only for single downloads -----

    var wifiIds: Set<String>
        get() = p.getStringSet("wifiIds", emptySet()).orEmpty()
        set(v) = p.edit { putStringSet("wifiIds", v) }

    /** The ones we paused ourselves for being on mobile data, to resume on Wi-Fi. */
    var autoPaused: Set<String>
        get() = p.getStringSet("autoPaused", emptySet()).orEmpty()
        set(v) = p.edit { putStringSet("autoPaused", v) }

    // ----- per download -----

    /** A folder chosen for one download: "" = Downloads, null = the default. */
    fun dest(id: String): String? = p.getString("dest:$id", null)
    fun setDest(id: String, folder: String) = p.edit { putString("dest:$id", folder) }

    /** The files of a torrent that were picked, as paths inside its folder. */
    fun picked(id: String): Set<String>? = p.getStringSet("picked:$id", null)
    fun setPicked(id: String, paths: Set<String>) = p.edit { putStringSet("picked:$id", paths) }

    /** Where a finished download's files were published. */
    fun saved(id: String): List<Saved> {
        val a = JSONArray(p.getString("saved:$id", null) ?: return emptyList())
        return a.objects().map { Saved(it.getString("name"), it.getString("uri")) }
    }

    fun setSaved(id: String, files: List<Saved>) = p.edit {
        putString("saved:$id", JSONArray(files.map { JSONObject().put("name", it.name).put("uri", it.uri) }).toString())
    }

    fun forget(id: String) {
        p.edit {
            remove("dest:$id")
            remove("picked:$id")
            remove("saved:$id")
        }
        if (id in wifiIds) wifiIds = wifiIds - id
        if (id in autoPaused) autoPaused = autoPaused - id
    }

    var rules: List<Rule>
        get() = JSONArray(p.getString("rules", "[]")).objects().map { o ->
            Rule(
                o.getBoolean("enabled"),
                o.getString("start"),
                if (o.isNull("stop")) null else o.getString("stop"),
                o.getJSONArray("days").let { d -> (0 until d.length()).map { d.getInt(it) }.toSet() },
            )
        }
        set(v) = p.edit {
            putString(
                "rules",
                JSONArray(
                    v.map {
                        JSONObject().put("enabled", it.enabled).put("start", it.start)
                            .put("stop", it.stop ?: JSONObject.NULL).put("days", JSONArray(it.days.sorted()))
                    },
                ).toString(),
            )
        }
}
