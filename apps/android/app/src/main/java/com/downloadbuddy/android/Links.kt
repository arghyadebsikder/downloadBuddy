package com.downloadbuddy.android

import java.net.URI
import java.net.URLDecoder

enum class LinkKind { MAGNET, TORRENT, WEB, NONE }

fun linkKind(text: String): LinkKind {
    val s = text.trim()
    if (s.any { it.isWhitespace() }) return LinkKind.NONE
    val lower = s.lowercase()
    return when {
        lower.startsWith("magnet:?") && s.length > 8 -> LinkKind.MAGNET
        !(lower.startsWith("http://") && s.length > 7 || lower.startsWith("https://") && s.length > 8) -> LinkKind.NONE
        lower.substringBefore('?').substringBefore('#').endsWith(".torrent") -> LinkKind.TORRENT
        else -> LinkKind.WEB
    }
}

/** What a `downloadbuddy:` link asks for: the address in `add?url=`, or null to just open the app. */
fun buddyLink(uri: String): String? {
    val parsed = runCatching { URI(uri) }.getOrNull() ?: return null
    if (!parsed.scheme.equals("downloadbuddy", ignoreCase = true) || parsed.host != "add") return null
    val value = parsed.rawQuery?.split('&')?.firstOrNull { it.startsWith("url=") }?.removePrefix("url=") ?: return null
    val url = runCatching { URLDecoder.decode(value, "UTF-8") }.getOrNull()?.trim() ?: return null
    return url.takeIf { linkKind(it) != LinkKind.NONE }
}
