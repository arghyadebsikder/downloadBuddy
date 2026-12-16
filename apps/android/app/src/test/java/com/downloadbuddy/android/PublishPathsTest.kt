package com.downloadbuddy.android

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test
import java.io.File
import kotlin.io.path.createTempDirectory

class PublishPathsTest {
    @Test
    fun foldersBelowTheDownloadFolder() {
        val base = "/storage/app/files/Download"
        assertEquals(emptyList<String>(), PublishPaths.segments(base, base))
        assertEquals(listOf("Video"), PublishPaths.segments(base, "$base/Video"))
        assertEquals(listOf("a", "b"), PublishPaths.segments("$base/", "$base/a/../b"))
        assertEquals(emptyList<String>(), PublishPaths.segments(base, "${base}x/y"))
        assertEquals("Download/DownloadBuddy/", PublishPaths.mediaStorePath(emptyList()))
        assertEquals("Download/DownloadBuddy/Video/", PublishPaths.mediaStorePath(listOf("Video")))
    }

    @Test
    fun subtitlesGoWithTheirVideo() {
        assertTrue(PublishPaths.isSidecar("clip.mp4", "clip.en.vtt"))
        assertTrue(PublishPaths.isSidecar("clip.mp4", "clip.srt"))
        assertFalse(PublishPaths.isSidecar("clip.mp4", "clip.mp4"))
        assertFalse(PublishPaths.isSidecar("clip.mp4", "clip.mkv"))
        assertFalse(PublishPaths.isSidecar("clip.mp4", "clip 2.en.vtt"))
        assertEquals("gz", PublishPaths.extension("a.tar.GZ"))
        assertEquals("", PublishPaths.extension("README"))
    }

    @Test
    fun onlyThePickedFilesOfATorrent() {
        val root = createTempDirectory().toFile()
        try {
            // The unpicked neighbour is longer: shared pieces were written into its end.
            File(root, "s").mkdirs()
            File(root, "s/e2.mkv").writeBytes(ByteArray(20))
            File(root, "s/e3.mkv").writeBytes(ByteArray(10))
            assertEquals(listOf("e3.mkv"), PublishPaths.picked(root, setOf("s/e3.mkv")).map { it.name }.toList())
            assertEquals(2, PublishPaths.picked(root, null).count())
        } finally {
            root.deleteRecursively()
        }
    }
}
