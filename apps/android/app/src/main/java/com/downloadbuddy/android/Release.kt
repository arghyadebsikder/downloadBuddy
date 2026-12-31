package com.downloadbuddy.android

import org.json.JSONObject

/** A published release that carries an APK. */
data class Release(val version: String, val url: String, val size: Long, val sha256: String?)

/**
 * GitHub's "latest release" answer, when it is newer than `current` and has an APK to install.
 * The APK is attached by hand after the release is drafted, so one without it is not offered.
 */
fun newerRelease(json: String, current: String): Release? {
    val o = JSONObject(json)
    val version = o.getString("tag_name").removePrefix("v")
    if (!isNewer(version, current)) return null
    val assets = o.getJSONArray("assets")
    for (i in 0 until assets.length()) {
        val a = assets.getJSONObject(i)
        if (!a.getString("name").endsWith(".apk", ignoreCase = true)) continue
        val url = a.getString("browser_download_url")
        if (!url.startsWith("https://")) continue
        val digest = if (a.isNull("digest")) "" else a.optString("digest")
        return Release(version, url, a.getLong("size"), digest.removePrefix("sha256:").takeIf { digest.startsWith("sha256:") })
    }
    return null
}

/** Compares "1.10.0" with "1.9.2" by their numbers. Anything after a "-" is not counted. */
fun isNewer(version: String, than: String): Boolean {
    fun parts(v: String) = v.substringBefore('-').split('.').map { it.toIntOrNull() ?: 0 }
    val a = parts(version)
    val b = parts(than)
    for (i in 0 until maxOf(a.size, b.size)) {
        val d = a.getOrElse(i) { 0 }.compareTo(b.getOrElse(i) { 0 })
        if (d != 0) return d > 0
    }
    return false
}
