package com.downloadbuddy.android

import org.json.JSONObject
import java.net.URI

/** What the engine's `linkClass` says about an address, from the address alone. */
enum class LinkClass {
    /** A page that is one video on a known video site: Download is offered at once. */
    VIDEO,

    /** Another page on a known video site: the video sheet opens at once but waits for the lookup. */
    VIDEO_SITE,

    /** Everything else, direct files included. */
    OTHER,
}

fun linkClassOf(word: String) = when (word) {
    "video" -> LinkClass.VIDEO
    "videoSite" -> LinkClass.VIDEO_SITE
    else -> LinkClass.OTHER
}

/** How far the lookup of a link has got. */
sealed interface Check {
    data object Idle : Check
    data object Checking : Check

    /** A plain file. `page`: it looks like a web page. */
    data class File(val info: JSONObject, val page: Boolean = false) : Check

    /** The engine's Resolution of a video, stream or playlist link. */
    data class Media(val res: JSONObject) : Check

    data class Bad(val message: String) : Check
}

/** What the link sheet shows. */
enum class Show {
    /** No link yet. */
    FORM,

    /** Asking the server what a file is. */
    CHECKING,

    /** A video's quality choices before the site has answered. */
    INSTANT,

    /** "Looking up the page": nothing to press until the site answers. */
    LOOKING_UP,
    FILE,
    FAILED,
    VIDEO,
    PLAYLIST,
    STREAM,
    PROTECTED,
    SIGN_IN,
    UNSUPPORTED,
    TOOLS_MISSING,
}

/** `wholePlaylist`: the playlist a video is part of was asked for. */
fun shows(cls: LinkClass, check: Check, wholePlaylist: Boolean = false): Show {
    val oneVideo = cls == LinkClass.VIDEO && !wholePlaylist
    return when (check) {
        Check.Idle -> Show.FORM
        Check.Checking -> when {
            oneVideo -> Show.INSTANT
            cls != LinkClass.OTHER -> Show.LOOKING_UP
            else -> Show.CHECKING
        }
        // A video can still be asked for when the lookup failed: the download looks again itself.
        is Check.Bad -> if (oneVideo) Show.INSTANT else Show.FAILED
        is Check.File -> Show.FILE
        is Check.Media -> when (check.res.optString("kind")) {
            "media" -> Show.VIDEO
            "playlist" -> Show.PLAYLIST
            "stream" -> Show.STREAM
            "protected" -> Show.PROTECTED
            "needsSignIn" -> Show.SIGN_IN
            "toolsMissing" -> Show.TOOLS_MISSING
            else -> Show.UNSUPPORTED
        }
    }
}

private val INSTANT = listOf("best", "p1080", "p720", "p480", "p360", "audioM4a", "audioMp3")

/** What is offered before the site has said what the video has, with the preferred one in its place. */
fun instantPresets(preferred: String?): List<String> {
    if (preferred == null || preferred in INSTANT || preferred !in ALL_PRESETS) return INSTANT
    return ALL_PRESETS.filter { it == preferred || it in INSTANT }
}

/** Every preset there is, in the order they are listed. */
private val ALL_PRESETS =
    listOf("best", "p4320", "p2160", "p1440", "p1080", "p720", "p480", "p360", "p240", "p144", "audioM4a", "audioMp3")

/**
 * A change to the link field that put a whole link there at once, rather than one more letter: there
 * is then no reason to wait for the person to stop typing.
 */
fun isPaste(old: String, new: String): Boolean {
    var start = 0
    while (start < old.length && start < new.length && old[start] == new[start]) start++
    var end = 0
    while (end < old.length - start && end < new.length - start && old[old.length - 1 - end] == new[new.length - 1 - end]) end++
    return new.length - start - end >= 8
}

/** "youtube.com" for https://www.youtube.com/watch?v=x. */
fun hostOf(url: String): String? =
    runCatching { URI(url.trim()).host }.getOrNull()?.lowercase()?.removePrefix("www.")?.ifEmpty { null }

/** The engine's Preview: a title and picture that arrive long before the lookup. */
data class Preview(val title: String?, val uploader: String?, val thumbnail: String?)

fun parsePreview(json: String): Preview {
    val o = JSONObject(json)
    fun text(k: String) = if (o.isNull(k)) null else o.optString(k).ifEmpty { null }
    return Preview(text("title"), text("uploader"), text("thumbnail"))
}
