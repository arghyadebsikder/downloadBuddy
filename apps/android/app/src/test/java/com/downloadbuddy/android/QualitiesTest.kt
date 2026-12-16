package com.downloadbuddy.android

import org.json.JSONObject
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

class QualitiesTest {
    private val youtube = JSONObject(
        """{"kind":"media","heights":[2160,1440,1080,720,360],"hasAudio":true,"qualities":[
            {"preset":"best","height":2160,"size":1468852876},
            {"preset":"p1440","height":1440,"size":800000000},
            {"preset":"p1080","height":1080,"size":300000000},
            {"preset":"p720","height":720,"size":162700000},
            {"preset":"p360","height":360,"size":28700000},
            {"preset":"audioM4a","height":null,"size":null},
            {"preset":"audioMp3","height":null,"size":19050000}]}""",
    )

    @Test fun readsTheListWithSizes() {
        val q = parseQualities(youtube)
        assertEquals(listOf("best", "p1440", "p1080", "p720", "p360", "audioM4a", "audioMp3"), q.map { it.preset })
        assertEquals(2160, q[0].height)
        assertEquals(1468852876L, q[0].size)
        assertNull(q[5].height)
        assertNull(q[5].size)
        assertEquals(19050000L, q[6].size)
    }

    @Test fun anOlderEngineGetsAShortListFromTheHeights() {
        val q = parseQualities(JSONObject("""{"heights":[1080,720],"hasAudio":true}"""))
        assertEquals(listOf("best", "p720", "p480", "audioM4a", "audioMp3"), q.map { it.preset })
        assertEquals(1080, q[0].height)
        assertTrue(q.all { it.size == null })
        assertEquals(listOf("best"), parseQualities(JSONObject("""{"heights":[]}""")).map { it.preset })
    }

    @Test fun readsTheHeightOfAPreset() {
        assertEquals(1440, presetHeight("p1440"))
        assertEquals(144, presetHeight("p144"))
        assertNull(presetHeight("best"))
        assertNull(presetHeight("audioMp3"))
        assertTrue(isAudioPreset("audioM4a") && isAudioPreset("audioMp3") && !isAudioPreset("p720"))
    }

    @Test fun ticksTheNearestChoiceToTheSavedOne() {
        val offered = parseQualities(youtube)
        assertEquals("best", pickPreset("p2160", offered)) // "best" is the 2160p row
        assertEquals("best", pickPreset("p4320", offered)) // taller than the video has
        assertEquals("p1080", pickPreset("p1080", offered))
        assertEquals("p360", pickPreset("p480", offered)) // 480 is not offered: next one down
        assertEquals("p360", pickPreset("p144", offered)) // below all of them: the smallest
        assertEquals("best", pickPreset("best", offered))
        assertEquals("audioMp3", pickPreset("audioMp3", offered))

        // A 1080p video and a 1080p preference must not drop to 720p.
        val fullHd = listOf(Quality("best", 1080, null), Quality("p720", 720, null))
        assertEquals("best", pickPreset("p1080", fullHd))
        assertEquals("best", pickPreset("audioMp3", fullHd)) // no audio on this page
    }
}
