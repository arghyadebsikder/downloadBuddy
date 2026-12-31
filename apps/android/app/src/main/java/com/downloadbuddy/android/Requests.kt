package com.downloadbuddy.android

import android.net.Uri

/** What a bottom sheet was opened for. */
sealed interface Request {
    /** A web link: a file or a video page. `name` is the page title or file name, if known. */
    data class Link(
        val url: String = "",
        val headers: List<Pair<String, String>> = emptyList(),
        val name: String? = null,
        val source: String? = null,
        /** The link was just read from the clipboard: it can still be changed. */
        val pasted: Boolean = false,
    ) : Request

    /** A magnet link, a web link to a .torrent, or a .torrent file on the device. */
    data class Torrent(
        val url: String? = null,
        val file: Uri? = null,
        val headers: List<Pair<String, String>> = emptyList(),
        /** It was pasted or typed here: another link can be put in instead. */
        val changeable: Boolean = false,
    ) : Request

    /** The links of a page, to pick from. */
    data class Links(
        val links: List<Pair<String, String>>,
        val headers: List<Pair<String, String>>,
        val source: String?,
    ) : Request

    data class Refresh(val id: String) : Request

    fun describe(): String = when (this) {
        is Link -> name ?: url
        is Torrent -> url ?: file?.lastPathSegment.orEmpty()
        is Links -> links.firstOrNull()?.first.orEmpty()
        is Refresh -> id
    }
}

/** Requests from the browser wait here, so no other app can make one up in an Intent. */
object Requests {
    private val map = LinkedHashMap<String, Request>()
    private var next = 0

    @Synchronized
    fun put(r: Request): String {
        val key = "r${System.currentTimeMillis()}-${next++}"
        map[key] = r
        if (map.size > 20) map.remove(map.keys.first())
        return key
    }

    @Synchronized
    fun get(key: String?): Request? = map[key]
}

/** The same headers the desktop sends for a browser's request. */
fun headersOf(cookies: String?, referrer: String?, userAgent: String?): List<Pair<String, String>> =
    listOfNotNull(
        cookies?.trim()?.takeIf { it.isNotEmpty() }?.let { "Cookie" to it },
        referrer?.takeIf { it.isNotEmpty() }?.let { "Referer" to it },
        userAgent?.trim()?.takeIf { it.isNotEmpty() }?.let { "User-Agent" to it },
    )
