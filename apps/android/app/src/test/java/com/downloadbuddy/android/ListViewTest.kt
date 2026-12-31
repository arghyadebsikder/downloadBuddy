package com.downloadbuddy.android

import org.json.JSONObject
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

class ListViewTest {
    private fun item(id: String, state: String, more: String = "") = download(
        JSONObject("""{"id":"$id","url":"https://x/$id.bin","state":"$state"$more}"""),
    )

    @Test
    fun groupsInTheDesktopsOrder() {
        val list = listOf(
            item("p", "paused"),
            item("q", "queued"),
            item("today", "completed", ""","completedAt":1000"""),
            item("old", "completed", ""","completedAt":10"""),
            item("x", "linkExpired"),
            item("f", "failed"),
            item("w", "waiting"),
            item("d", "downloading"),
            item("v", "verifying"),
        )
        val groups = grouped(list, todayStart = 500)
        assertEquals(Group.entries, groups.map { it.first })
        assertEquals(
            listOf(listOf("d", "v"), listOf("x", "f"), listOf("q", "w"), listOf("p"), listOf("today"), listOf("old")),
            groups.map { g -> g.second.map { it.id } },
        )
        assertEquals(emptyList<Any>(), grouped(emptyList(), 0))
    }

    @Test
    fun totalsAtTheTop() {
        val t = totals(
            listOf(
                item("a", "downloading", ""","speed":300"""),
                item("b", "probing"),
                item("c", "waiting", ""","speed":9"""),
                item("d", "queued"),
                item("e", "paused"),
                item("s", "completed", ""","seeding":{"uploaded":1,"ratio":1,"upSpeed":1,"peers":1}"""),
            ),
        )
        assertEquals(Totals(speed = 300, downloading = 2, waiting = 2, paused = 1, seeding = 1), t)
    }

    @Test
    fun searchLooksAtTheNameAndTheAddress() {
        val d = item("a", "queued", ""","fileName":"Kayaking.mp4"""")
        assertTrue(d.found(""))
        assertTrue(d.found(" kayak "))
        assertTrue(d.found("x/a.bin"))
        assertFalse(d.found("canoe"))
    }

    @Test
    fun theRowIsAProgressBarWhileSomethingCanStillFillIt() {
        val half = item("a", "downloading", ""","size":10,"downloaded":5""")
        assertTrue(half.hasTrack(null))
        assertEquals(0.5f, half.trackFraction(null)!!, 0f)
        assertTrue(item("b", "paused").hasTrack(null))
        assertFalse(item("c", "queued").hasTrack(null))
        assertFalse(item("d", "completed").hasTrack(null))
        // Being moved to its folder.
        assertTrue(item("d", "completed").hasTrack(0.25f))
        assertEquals(0.25f, item("d", "completed").trackFraction(0.25f)!!, 0f)
        // Nothing known: it sweeps.
        assertNull(item("e", "downloading").trackFraction(null))
        assertNull(item("f", "probing").trackFraction(null))
        assertNull(item("g", "downloading", ""","size":10,"downloaded":5,"live":true""").trackFraction(null))
    }

    @Test
    fun movesWithinTheQueue() {
        val queue = listOf("a", "b", "c")
        assertEquals(Move("a"), moveTarget(queue, "b", up = true))
        assertEquals(Move(null), moveTarget(queue, "b", up = false))
        assertEquals(Move("c"), moveTarget(queue, "a", up = false))
        assertNull(moveTarget(queue, "a", up = true))
        assertNull(moveTarget(queue, "c", up = false))
        assertNull(moveTarget(queue, "z", up = true))
    }
}
