package io.github.shizum4.hikarimusic.shared.network

import kotlin.test.Test
import kotlin.test.assertFalse
import kotlin.test.assertTrue

class YouTubeWriteGuardTest {
    @Test
    fun writesAreRecognisedAndReadsAreNot() {
        assertTrue(isYouTubeAccountWrite("music.youtube.com", "/youtubei/v1/like/like"))
        assertTrue(isYouTubeAccountWrite("music.youtube.com", "/youtubei/v1/browse/edit_playlist"))
        assertTrue(isYouTubeAccountWrite("s.youtube.com", "/api/stats/watchtime"))
        assertFalse(isYouTubeAccountWrite("music.youtube.com", "/youtubei/v1/player"))
        assertFalse(isYouTubeAccountWrite("music.youtube.com", "/youtubei/v1/browse"))
        assertFalse(isYouTubeAccountWrite("evil-youtube.com", "/youtubei/v1/like/like"))
    }
}
