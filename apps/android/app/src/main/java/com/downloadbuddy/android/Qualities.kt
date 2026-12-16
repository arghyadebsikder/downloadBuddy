package com.downloadbuddy.android

import org.json.JSONObject

/** One row of the quality list: what the user can pick and about how big it will be. */
data class Quality(val preset: String, val height: Int?, val size: Long?)

/** The picks offered for a whole playlist, where no single video's formats are known. */
val PLAYLIST_PRESETS = listOf("best", "p2160", "p1440", "p1080", "p720", "p480", "p360", "audioM4a", "audioMp3")

fun isAudioPreset(preset: String) = preset == "audioM4a" || preset == "audioMp3"

/** The height a preset such as `p1080` stands for; null for `best` and the audio picks. */
fun presetHeight(preset: String): Int? =
    if (preset.length > 1 && preset[0] == 'p') preset.drop(1).toIntOrNull() else null

/**
 * The list for a single video. Newer engines send `qualities` (with sizes); an older one only sends the heights it
 * found, so a short list is made from those.
 */
fun parseQualities(r: JSONObject): List<Quality> {
    r.optJSONArray("qualities")?.let { a ->
        return (0 until a.length()).map { i ->
            val q = a.getJSONObject(i)
            Quality(
                q.getString("preset"),
                if (q.isNull("height")) null else q.getInt("height"),
                if (q.isNull("size")) null else q.getLong("size"),
            )
        }
    }
    val heights = r.optJSONArray("heights")?.let { a -> (0 until a.length()).map { a.getInt(it) } }.orEmpty()
    val max = heights.maxOrNull() ?: 0
    return buildList {
        add(Quality("best", max.takeIf { it > 0 }, null))
        if (max > 1080) add(Quality("p1080", 1080, null))
        if (max > 720) add(Quality("p720", 720, null))
        if (max > 480) add(Quality("p480", 480, null))
        if (r.optBoolean("hasAudio")) {
            add(Quality("audioM4a", null, null))
            add(Quality("audioMp3", null, null))
        }
    }
}

/**
 * The row to tick first: the saved choice if it is offered, otherwise the tallest resolution at or below it, otherwise
 * the smallest one offered. The "best" row stands for the video's tallest resolution, so it counts by its height. A
 * saved audio choice on a page without audio falls back to the best video.
 */
fun pickPreset(wanted: String, offered: List<Quality>): String {
    if (offered.any { it.preset == wanted }) return wanted
    val want = presetHeight(wanted) ?: return "best"
    val video = offered.filter { it.height != null && !isAudioPreset(it.preset) }
    val pick = video.filter { it.height!! <= want }.maxByOrNull { it.height!! } ?: video.minByOrNull { it.height!! }
    return pick?.preset ?: "best"
}
