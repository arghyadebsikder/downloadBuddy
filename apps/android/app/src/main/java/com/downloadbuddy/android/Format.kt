package com.downloadbuddy.android

import java.util.Locale

private val UNITS = listOf("B", "KB", "MB", "GB", "TB")

/** Binary units, one decimal above bytes, as on the desktop: 812 B, 4.2 MB, 1.8 GB. */
fun formatSize(n: Long): String {
    var v = n.toDouble()
    var u = 0
    while (v >= 1024 && u < UNITS.size - 1) {
        v /= 1024
        u++
    }
    return if (u == 0) "$n B" else String.format(Locale.US, "%.1f %s", v, UNITS[u])
}

fun formatSpeed(n: Long) = "${formatSize(n)}/s"

/** The two largest units. */
fun formatEta(secs: Long): String = when {
    secs < 60 -> "$secs s"
    secs < 3600 -> "${secs / 60} min ${secs % 60} s"
    secs < 86400 -> "${secs / 3600} h ${secs % 3600 / 60} min"
    else -> "${secs / 86400} d ${secs % 86400 / 3600} h"
}

/** A media length or a countdown: 4:05, 1:02:03. */
fun formatDuration(secs: Long): String =
    if (secs >= 3600) String.format(Locale.US, "%d:%02d:%02d", secs / 3600, secs % 3600 / 60, secs % 60)
    else String.format(Locale.US, "%d:%02d", secs / 60, secs % 60)

/** Capped at 99 while unfinished; null when the size is unknown. */
fun percent(done: Long, size: Long?): Int? =
    if (size == null || size <= 0) null else minOf(99L, done * 100 / size).toInt()

/** "482913" -> "482 913". */
fun formatCode(code: String) = if (code.length == 6) code.substring(0, 3) + " " + code.substring(3) else code
