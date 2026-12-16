package com.downloadbuddy.android

import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Test

class LinksTest {
    @Test
    fun kinds() {
        assertEquals(LinkKind.WEB, linkKind(" https://example.com/a.zip "))
        assertEquals(LinkKind.MAGNET, linkKind("magnet:?xt=urn:btih:abc"))
        assertEquals(LinkKind.TORRENT, linkKind("https://example.com/x.TORRENT?key=1"))
        assertEquals(LinkKind.NONE, linkKind("file:///sdcard/a"))
        assertEquals(LinkKind.NONE, linkKind("https://"))
        assertEquals(LinkKind.NONE, linkKind("magnet:?"))
        assertEquals(LinkKind.NONE, linkKind("see https://example.com"))
    }

    @Test
    fun appLinks() {
        // A decoded space isn't a link any more.
        assertNull(buddyLink("downloadbuddy://add?url=https%3A%2F%2Fexample.com%2Fa%20b"))
        assertEquals(
            "https://example.com/v?id=1&t=2",
            buddyLink("downloadbuddy://add?url=https%3A%2F%2Fexample.com%2Fv%3Fid%3D1%26t%3D2"),
        )
        assertEquals("magnet:?xt=urn:btih:abc", buddyLink("downloadbuddy://add?url=magnet%3A%3Fxt%3Durn%3Abtih%3Aabc"))
        assertNull(buddyLink("downloadbuddy://add"))
        assertNull(buddyLink("downloadbuddy://add?url=file%3A%2F%2F%2Fetc%2Fhosts"))
        assertNull(buddyLink("downloadbuddy://other?url=https%3A%2F%2Fexample.com"))
        assertNull(buddyLink("https://add?url=https%3A%2F%2Fexample.com"))
        assertNull(buddyLink("downloadbuddy://add?url=%ZZ"))
    }
}
