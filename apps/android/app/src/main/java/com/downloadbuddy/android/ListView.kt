package com.downloadbuddy.android

/** The groups of the downloads screen, in the order they show (the desktop's). */
enum class Group { DOWNLOADING, NEEDS_YOU, WAITING, PAUSED, TODAY, EARLIER }

/** `todayStart` is midnight in seconds. */
fun groupOf(d: Download, todayStart: Long): Group = when {
    d.done -> if ((d.completedAt ?: d.createdAt) >= todayStart) Group.TODAY else Group.EARLIER
    d.state == "paused" -> Group.PAUSED
    d.state == "linkExpired" || d.state == "failed" -> Group.NEEDS_YOU
    d.state == "queued" || d.state == "waiting" -> Group.WAITING
    else -> Group.DOWNLOADING
}

/** The groups that have something, each in the order of `items` (the queue's, then newest finished). */
fun grouped(items: List<Download>, todayStart: Long): List<Pair<Group, List<Download>>> {
    val found = items.groupBy { groupOf(it, todayStart) }
    return Group.entries.mapNotNull { g -> found[g]?.let { g to it } }
}

/** What the top of the screen says: how fast everything is, and how much is going on. */
data class Totals(val speed: Long, val downloading: Int, val waiting: Int, val paused: Int, val seeding: Int)

fun totals(items: List<Download>) = Totals(
    speed = items.filter { it.running }.sumOf { it.speed },
    downloading = items.count { it.running },
    waiting = items.count { it.state == "queued" || it.state == "waiting" },
    paused = items.count { it.state == "paused" },
    seeding = items.count { it.seeding != null },
)

/** Whether the search box's text is in the name or the address. */
fun Download.found(query: String): Boolean {
    val q = query.trim()
    return q.isEmpty() || name.contains(q, ignoreCase = true) || url.contains(q, ignoreCase = true)
}

/** Which rows are their own progress bar. `saving`: it is being moved to its folder. */
fun Download.hasTrack(saving: Float?) =
    saving != null || running || state == "paused"

/** How much of the row is filled; null = not known, so it sweeps. */
fun Download.trackFraction(saving: Float?): Float? = when {
    saving != null -> saving
    state == "verifying" -> verifyProgress
    state == "probing" || (running && (live || size == null || size <= 0)) -> null
    size == null || size <= 0 -> 0f
    else -> (downloaded.toFloat() / size).coerceIn(0f, 1f)
}

/** Where "Move up" or "Move down" puts a download: before `before` (null = at the end). */
data class Move(val before: String?)

/** `queue` is the unfinished downloads in the order they start; null when it can't move that way. */
fun moveTarget(queue: List<String>, id: String, up: Boolean): Move? {
    val i = queue.indexOf(id)
    if (i < 0 || (up && i == 0) || (!up && i == queue.lastIndex)) return null
    return Move(if (up) queue[i - 1] else queue.getOrNull(i + 2))
}
