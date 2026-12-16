package com.downloadbuddy.android

import java.time.LocalDateTime
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Test

// 2026-12-14 is a Monday. The same cases as the engine's schedule.rs, plus the next alarm.
class SchedulesTest {
    private fun t(s: String) = LocalDateTime.parse(s)
    private fun rule(start: String, stop: String?, vararg days: Int) = Rule(true, start, stop, days.toSet())
    private fun due(r: Rule, from: String, to: String) = Schedules.due(listOf(r), t(from), t(to)).map { it.start }

    @Test
    fun firesOnceWhenTheTimeIsCrossed() {
        val r = rule("01:00", null, 0)
        assertEquals(listOf(true), due(r, "2026-12-14T00:59", "2026-12-14T01:00"))
        assertEquals(emptyList<Boolean>(), due(r, "2026-12-14T01:00", "2026-12-14T01:01"))
        assertEquals(emptyList<Boolean>(), due(r, "2026-12-15T00:59", "2026-12-15T01:00"))
    }

    @Test
    fun overnightRulesStopTheNextDay() {
        val r = rule("23:00", "06:00", 0)
        assertEquals(listOf(false), due(r, "2026-12-15T05:59", "2026-12-15T06:00"))
        assertEquals(emptyList<Boolean>(), due(r, "2026-12-14T05:59", "2026-12-14T06:00"))
        // A very late alarm gets both, in order.
        assertEquals(listOf(true, false), due(r, "2026-12-14T22:59", "2026-12-15T08:00"))
    }

    @Test
    fun nextAlarm() {
        val rules = listOf(rule("01:00", "07:00", 0, 2))
        assertEquals(t("2026-12-14T01:00"), Schedules.next(rules, t("2026-12-14T00:00")))
        assertEquals(t("2026-12-14T07:00"), Schedules.next(rules, t("2026-12-14T01:00")))
        assertEquals(t("2026-12-16T01:00"), Schedules.next(rules, t("2026-12-14T07:00")))
        assertEquals(t("2026-12-21T01:00"), Schedules.next(rules, t("2026-12-16T07:00")))
        // Sunday night into Monday morning.
        assertEquals(t("2026-12-14T06:00"), Schedules.next(listOf(rule("23:00", "06:00", 6)), t("2026-12-14T00:00")))
    }

    @Test
    fun nothingToDo() {
        assertNull(Schedules.next(emptyList(), t("2026-12-14T00:00")))
        assertNull(Schedules.next(listOf(Rule(enabled = false)), t("2026-12-14T00:00")))
        assertNull(Schedules.next(listOf(rule("25:00", null, 0)), t("2026-12-14T00:00")))
        assertNull(Schedules.next(listOf(rule("01:00", null)), t("2026-12-14T00:00")))
    }
}
