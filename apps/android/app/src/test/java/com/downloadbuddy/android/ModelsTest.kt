package com.downloadbuddy.android

import org.json.JSONObject
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

class ModelsTest {
    private fun view(id: String, state: String, pos: Int, completedAt: String = "null") = download(
        JSONObject(
            """{"id":"$id","url":"https://x/$id.bin","fileName":"","state":"$state","queuePos":$pos,
                "size":null,"completedAt":$completedAt,"waitReason":null}""",
        ),
    )

    @Test
    fun readsTheEnginesViewAndProgress() {
        val d = view("a", "downloading", 1)
        assertNull(d.size)
        assertNull(d.seeding)
        assertNull(d.location)
        assertEquals("a.bin", d.name)
        val p = d.progressed(JSONObject("""{"id":"a","downloaded":5,"size":10,"speed":2,"etaSecs":3,"connectionsActive":4}"""))
        assertEquals(5L, p.downloaded)
        assertEquals(10L, p.size)
        assertEquals(3L, p.etaSecs)
        val s = view("b", "completed", 2)
            .progressed(JSONObject("""{"id":"b","seeding":{"uploaded":1,"ratio":0.5,"upSpeed":2,"peers":3}}"""))
        assertEquals(3, s.seeding?.peers)
        assertTrue(s.busy && s.matches(Filter.ACTIVE) && s.matches(Filter.DONE))
    }

    @Test
    fun queueOrderThenFinishedNewestFirst() {
        val list = listOf(
            view("old", "completed", 1, "100"),
            view("second", "queued", 5),
            view("new", "completed", 2, "200"),
            view("first", "paused", 3),
        )
        assertEquals(listOf("first", "second", "new", "old"), sorted(list).map { it.id })
    }
}
