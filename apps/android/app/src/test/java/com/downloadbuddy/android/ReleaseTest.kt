package com.downloadbuddy.android

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

class ReleaseTest {
    private val sha = "a".repeat(64)

    private fun answer(tag: String, vararg assets: String) = """{"tag_name":"$tag","assets":[${assets.joinToString(",")}]}"""

    private fun asset(name: String, digest: String = "\"sha256:$sha\"", url: String = "https://example.test/$name") =
        """{"name":"$name","size":42,"digest":$digest,"browser_download_url":"$url"}"""

    @Test
    fun versionsCompareByTheirNumbers() {
        assertTrue(isNewer("1.10.0", "1.9.2"))
        assertTrue(isNewer("2.0", "1.9.9"))
        assertTrue(isNewer("1.0.1", "1.0"))
        assertFalse(isNewer("1.0.0", "1.0.0"))
        assertFalse(isNewer("1.0", "1.0.0"))
        assertFalse(isNewer("0.9.9", "1.0.0"))
    }

    @Test
    fun aNewerReleaseIsOfferedWithItsApk() {
        val found = newerRelease(answer("v1.0.1", asset("Download.Buddy_x64-setup.exe"), asset("app-release.apk")), "1.0.0")
        assertEquals(Release("1.0.1", "https://example.test/app-release.apk", 42, sha), found)
    }

    @Test
    fun aChecksumThatIsNotThereIsNotAskedFor() {
        assertNull(newerRelease(answer("v1.0.1", asset("a.apk", digest = "null")), "1.0.0")!!.sha256)
    }

    @Test
    fun nothingIsOfferedWithoutANewerVersionAndASafeApk() {
        assertNull(newerRelease(answer("v1.0.0", asset("a.apk")), "1.0.0"))
        assertNull(newerRelease(answer("v1.0.1", asset("setup.exe")), "1.0.0"))
        assertNull(newerRelease(answer("v1.0.1", asset("a.apk", url = "http://example.test/a.apk")), "1.0.0"))
    }
}
