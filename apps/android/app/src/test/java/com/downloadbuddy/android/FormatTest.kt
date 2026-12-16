package com.downloadbuddy.android

import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Test

class FormatTest {
    @Test
    fun sizesAndTimes() {
        assertEquals("812 B", formatSize(812))
        assertEquals("1.0 KB", formatSize(1024))
        assertEquals("4.2 MB", formatSize(4_404_019))
        assertEquals("1.8 GB", formatSize(1_932_735_283))
        assertEquals("6.1 MB/s", formatSpeed(6_396_314))
        assertEquals("45 s", formatEta(45))
        assertEquals("1 min 5 s", formatEta(65))
        assertEquals("2 h 3 min", formatEta(7_380))
        assertEquals("1 d 1 h", formatEta(90_000))
        assertEquals("1:52", formatDuration(112))
        assertEquals("1:02:03", formatDuration(3_723))
        assertEquals("482 913", formatCode("482913"))
    }

    @Test
    fun percentStopsAt99() {
        assertNull(percent(10, null))
        assertNull(percent(10, 0))
        assertEquals(50, percent(5, 10))
        assertEquals(99, percent(10, 10))
    }
}
