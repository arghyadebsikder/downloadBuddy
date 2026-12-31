package com.downloadbuddy.android

import org.json.JSONObject
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

class LinkViewTest {
    private fun media(kind: String) = Check.Media(JSONObject("""{"kind":"$kind"}"""))

    @Test
    fun instantListHasThePreferredPresetInItsPlace() {
        val usual = listOf("best", "p1080", "p720", "p480", "p360", "audioM4a", "audioMp3")
        assertEquals(usual, instantPresets("best"))
        assertEquals(usual, instantPresets("audioMp3"))
        assertEquals(usual, instantPresets(null))
        assertEquals(usual, instantPresets("nonsense"))
        assertEquals(
            listOf("best", "p1440", "p1080", "p720", "p480", "p360", "audioM4a", "audioMp3"),
            instantPresets("p1440"),
        )
        assertEquals(
            listOf("best", "p1080", "p720", "p480", "p360", "p144", "audioM4a", "audioMp3"),
            instantPresets("p144"),
        )
    }

    @Test
    fun readsTheEnginesLinkClass() {
        assertEquals(LinkClass.VIDEO, linkClassOf("video"))
        assertEquals(LinkClass.VIDEO_SITE, linkClassOf("videoSite"))
        assertEquals(LinkClass.OTHER, linkClassOf("other"))
    }

    @Test
    fun aVideoOffersItsChoicesAtOnceAndAfterAFailure() {
        assertEquals(Show.INSTANT, shows(LinkClass.VIDEO, Check.Checking))
        assertEquals(Show.INSTANT, shows(LinkClass.VIDEO, Check.Bad("no answer")))
        assertEquals(Show.VIDEO, shows(LinkClass.VIDEO, media("media")))
    }

    @Test
    fun otherPagesOfAVideoSiteWaitForTheLookup() {
        assertEquals(Show.LOOKING_UP, shows(LinkClass.VIDEO_SITE, Check.Checking))
        assertEquals(Show.FAILED, shows(LinkClass.VIDEO_SITE, Check.Bad("no answer")))
        assertEquals(Show.PLAYLIST, shows(LinkClass.VIDEO_SITE, media("playlist")))
        // The playlist a video is part of is such a page too.
        assertEquals(Show.LOOKING_UP, shows(LinkClass.VIDEO, Check.Checking, wholePlaylist = true))
        assertEquals(Show.FAILED, shows(LinkClass.VIDEO, Check.Bad("no"), wholePlaylist = true))
    }

    @Test
    fun otherLinksBehaveAsBefore() {
        assertEquals(Show.FORM, shows(LinkClass.OTHER, Check.Idle))
        assertEquals(Show.CHECKING, shows(LinkClass.OTHER, Check.Checking))
        assertEquals(Show.FILE, shows(LinkClass.OTHER, Check.File(JSONObject())))
        assertEquals(Show.FAILED, shows(LinkClass.OTHER, Check.Bad("404")))
    }

    @Test
    fun eachAnswerHasItsView() {
        val expected = mapOf(
            "media" to Show.VIDEO,
            "playlist" to Show.PLAYLIST,
            "stream" to Show.STREAM,
            "protected" to Show.PROTECTED,
            "needsSignIn" to Show.SIGN_IN,
            "unsupported" to Show.UNSUPPORTED,
            "toolsMissing" to Show.TOOLS_MISSING,
        )
        for (cls in LinkClass.entries) {
            for ((kind, view) in expected) assertEquals(view, shows(cls, media(kind)))
        }
        // A direct file on a video site is still a file.
        assertEquals(Show.FILE, shows(LinkClass.VIDEO, Check.File(JSONObject())))
    }

    @Test
    fun tellsAPasteFromTyping() {
        assertTrue(isPaste("", "https://youtu.be/abc"))
        assertTrue(isPaste("https://a.example/x", "https://other.example/y/z.zip"))
        assertFalse(isPaste("https://youtu.be/ab", "https://youtu.be/abc"))
        assertFalse(isPaste("https://youtu.be/abc", "https://youtu.be/ab"))
        assertFalse(isPaste("abc", "abc"))
    }

    @Test
    fun readsTheHostAndThePreview() {
        assertEquals("youtube.com", hostOf("https://www.youtube.com/watch?v=x"))
        assertEquals("example.org", hostOf(" http://Example.org:8080/a%20b "))
        assertNull(hostOf("not a link"))
        val p = parsePreview("""{"title":"A","uploader":null,"thumbnail":""}""")
        assertEquals(Preview("A", null, null), p)
    }
}
