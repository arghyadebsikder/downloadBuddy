package com.downloadbuddy.android

import org.json.JSONObject
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Test

class NotificationsTest {
    private fun d(id: String, state: String) = download(JSONObject("""{"id":"$id","state":"$state"}"""))
    private fun seeding(id: String) = d(id, "completed").copy(seeding = Seeding(0, 0f, 0, 0))
    private fun carriedOf(vararg items: Download, saving: Set<String> = emptySet()) =
        carried(items.toList(), saving.associateWith { 0.5f })?.id

    /** Neither going on nor about to: these have no say in which one is carried. */
    private val stopped = listOf("paused", "completed", "failed", "linkExpired")
        .map { d(it, it) }.toTypedArray()

    @Test
    fun theOnlyMovingDownloadIsCarried() {
        val others = arrayOf(*stopped, d("queued", "queued"), d("waiting", "waiting"))
        for (state in listOf("probing", "downloading", "verifying")) {
            assertEquals("a", carriedOf(*others, d("a", state)))
        }
        assertEquals("a", carriedOf(*others, seeding("a")))
        assertEquals("a", carriedOf(*others, d("a", "completed"), saving = setOf("a")))
    }

    @Test
    fun theOnlyQueuedOrWaitingOneIsCarriedWhenNothingMoves() {
        for (state in listOf("queued", "waiting")) {
            assertEquals("a", carriedOf(*stopped, d("a", state)))
        }
    }

    @Test
    fun noneIsCarriedWhenNothingIsGoingOnOrSeveralWait() {
        assertNull(carriedOf())
        assertNull(carriedOf(*stopped))
        // Still listed as being saved, but removed meanwhile.
        assertNull(carriedOf(*stopped, saving = setOf("gone")))
        assertNull(carriedOf(*stopped, d("a", "queued"), d("b", "waiting")))
    }

    @Test
    fun noneIsCarriedWhenSeveralMove() {
        val a = d("a", "downloading")
        assertNull(carriedOf(a, d("b", "probing")))
        assertNull(carriedOf(a, seeding("b")))
        assertNull(carriedOf(a, d("b", "completed"), saving = setOf("b")))
        assertNull(carriedOf(seeding("a"), seeding("b")))
    }

    @Test
    fun theOneJustPausedKeepsTheNotificationUntilSomethingElseNeedsIt() {
        fun last(vararg items: Download) = carried(items.toList(), emptyMap(), "a")?.id
        assertEquals("a", last(d("a", "paused"), d("b", "completed")))
        // Something else to do: the paused one gets its own notification back.
        assertEquals("b", last(d("a", "paused"), d("b", "downloading")))
        assertEquals("b", last(d("a", "paused"), d("b", "queued")))
        assertNull(last(d("a", "paused"), d("b", "queued"), d("c", "waiting")))
        // Only a paused one stays: a finished or failed one has its own message.
        assertNull(last(d("a", "completed")))
        assertNull(last(d("a", "failed")))
        assertNull(last(d("b", "paused")))
    }
}
