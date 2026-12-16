package com.downloadbuddy.android

import java.time.LocalDateTime
import java.time.LocalTime

/** "Start at 01:00, stop at 07:00". `days` are the start days, 0 = Monday. */
data class Rule(
    val enabled: Boolean = true,
    val start: String = "01:00",
    val stop: String? = "07:00",
    val days: Set<Int> = (0..6).toSet(),
)

data class Planned(val at: LocalDateTime, val start: Boolean)

/** The same rules as the engine's schedule.rs, here because alarms must work with the app closed. */
object Schedules {
    fun parseTime(s: String): LocalTime? = runCatching { LocalTime.parse(s) }.getOrNull()

    /** Events of the rules that begin on the days around `from`..`to`, in time order. */
    private fun events(rules: List<Rule>, from: LocalDateTime, to: LocalDateTime): List<Planned> {
        val out = mutableListOf<Planned>()
        var date = from.toLocalDate().minusDays(1)
        while (!date.isAfter(to.toLocalDate())) {
            val day = date.dayOfWeek.value - 1
            for (r in rules) {
                if (!r.enabled || day !in r.days) continue
                val start = parseTime(r.start) ?: continue
                out += Planned(date.atTime(start), true)
                val stop = r.stop?.let { parseTime(it) } ?: continue
                // A stop at or before the start is the next morning.
                out += Planned(if (stop > start) date.atTime(stop) else date.plusDays(1).atTime(stop), false)
            }
            date = date.plusDays(1)
        }
        return out.sortedBy { it.at }
    }

    /** What happens after `from`, up to and including `to`. */
    fun due(rules: List<Rule>, from: LocalDateTime, to: LocalDateTime): List<Planned> =
        events(rules, from, to).filter { it.at > from && it.at <= to }

    /** When the next thing happens, if ever. */
    fun next(rules: List<Rule>, after: LocalDateTime): LocalDateTime? =
        events(rules, after, after.plusDays(8)).firstOrNull { it.at > after }?.at
}
