package com.downloadbuddy.android

import org.json.JSONArray
import org.json.JSONObject

data class Seeding(val uploaded: Long, val ratio: Float, val upSpeed: Long, val peers: Int)

/** The engine's DownloadView (the same JSON the desktop gets). */
data class Download(
    val id: String,
    val url: String,
    val fileName: String,
    val dir: String,
    val category: String,
    val size: Long?,
    val downloaded: Long,
    val speed: Long,
    val etaSecs: Long?,
    val state: String,
    val errorCode: String?,
    val errorMessage: String?,
    val waitReason: String?,
    val connections: Int,
    val resumable: Boolean,
    val queuePos: Double,
    val createdAt: Long,
    val completedAt: Long?,
    val kind: String,
    val stage: String?,
    val live: Boolean,
    val verifyProgress: Float?,
    val seeding: Seeding?,
    val location: String?,
) {
    val done get() = state == "completed"
    val running get() = state == "probing" || state == "downloading" || state == "verifying"

    /** Something is going on or will by itself: the process should stay alive for it. */
    val busy get() = running || state == "queued" || state == "waiting" || seeding != null

    /** Waiting for Wi-Fi or power: nothing will happen until that changes. */
    val held get() = state == "waiting" && waitReason == "constraint"
    val name get() = fileName.ifEmpty { url.substringBefore('?').trimEnd('/').substringAfterLast('/') }
}

enum class Filter { ALL, ACTIVE, QUEUED, DONE, FAILED }

fun Download.matches(f: Filter) = when (f) {
    Filter.ALL -> true
    Filter.ACTIVE -> running || seeding != null
    Filter.QUEUED -> state == "queued" || state == "waiting" || state == "paused"
    Filter.DONE -> done
    Filter.FAILED -> state == "failed" || state == "linkExpired"
}

/** Unfinished ones in queue order (the order they start in), then finished ones, newest first. */
fun sorted(items: Collection<Download>): List<Download> =
    items.sortedWith(
        compareBy<Download> { it.done }
            .thenBy { if (it.done) -(it.completedAt ?: 0L).toDouble() else it.queuePos },
    )

private fun JSONObject.textOrNull(k: String): String? = if (isNull(k)) null else optString(k)
private fun JSONObject.longOrNull(k: String): Long? = if (isNull(k)) null else optLong(k)

private fun seeding(o: JSONObject?) = o?.let {
    Seeding(it.optLong("uploaded"), it.optDouble("ratio", 0.0).toFloat(), it.optLong("upSpeed"), it.optInt("peers"))
}

fun download(o: JSONObject) = Download(
    id = o.getString("id"),
    url = o.optString("url"),
    fileName = o.optString("fileName"),
    dir = o.optString("dir"),
    category = o.optString("category"),
    size = o.longOrNull("size"),
    downloaded = o.optLong("downloaded"),
    speed = o.optLong("speed"),
    etaSecs = o.longOrNull("etaSecs"),
    state = o.optString("state"),
    errorCode = o.optJSONObject("error")?.optString("code"),
    errorMessage = o.optJSONObject("error")?.optString("message"),
    waitReason = o.textOrNull("waitReason"),
    connections = o.optInt("connectionsActive"),
    resumable = o.optBoolean("resumable"),
    queuePos = o.optDouble("queuePos", 0.0),
    createdAt = o.optLong("createdAt"),
    completedAt = o.longOrNull("completedAt"),
    kind = o.optString("kind", "http"),
    stage = o.textOrNull("stage"),
    live = o.optBoolean("live"),
    verifyProgress = if (o.isNull("verifyProgress")) null else o.optDouble("verifyProgress").toFloat(),
    seeding = seeding(o.optJSONObject("seeding")),
    location = o.textOrNull("location"),
)

/** A ProgressItem laid over the download it belongs to. */
fun Download.progressed(p: JSONObject) = copy(
    downloaded = p.optLong("downloaded", downloaded),
    size = p.longOrNull("size") ?: size,
    stage = p.textOrNull("stage"),
    speed = p.optLong("speed"),
    etaSecs = p.longOrNull("etaSecs"),
    connections = p.optInt("connectionsActive"),
    seeding = seeding(p.optJSONObject("seeding")),
)

fun JSONArray.objects(): List<JSONObject> = (0 until length()).map { getJSONObject(it) }
fun JSONArray.strings(): List<String> = (0 until length()).map { getString(it) }
