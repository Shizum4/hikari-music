package io.github.shizum4.hikarimusic.android.sync

import io.github.shizum4.hikarimusic.shared.takeout.Takeout
import org.junit.Assert.assertEquals
import org.junit.Test

class TakeoutTest {
    @Test
    fun readsAReducedTakeout() {
        val data =
            Takeout.parse(
                mapOf(
                    "Takeout/YouTube and YouTube Music/music (library and uploads)/music library songs.csv" to
                        "Video ID,Song Title,Album Title,Artist Name 1,Artist Name 2\nCb0JZhdmjtg,IRIS OUT,IRIS OUT,Kenshi Yonezu,\n -AvYfjmM7ww,Dash,Album,Someone,\n7tNoSD0cei4,\"Kiss, Me\",Album,Roy Bee,Julien\n",
                    "Takeout/YouTube and YouTube Music/playlists/playlists.csv" to
                        "Playlist ID,Add new videos to top,Playlist Title (Original),Playlist Visibility\nPLa,False,I'm on speed,Public\nPLb,True,Watch later,Private\n\n\n",
                    "Takeout/YouTube and YouTube Music/playlists/I_m on speed-videos.csv" to
                        "Video ID,Playlist Video Creation Timestamp\nhGM00mCW4lY,2026-09-04T03:42:42+00:00\n",
                    "Takeout/YouTube and YouTube Music/playlists/Watch later-videos.csv" to
                        "Video ID,Playlist Video Creation Timestamp\ngE0oBIy6rMA,2026-11-28T01:25:25+00:00\n",
                    "Takeout/YouTube and YouTube Music/history/watch-history.html" to
                        "<div class=\"outer-cell x\"><p>YouTube Music<br></p><div>Watched <a href=\"https://music.youtube.com/watch?v=hGM00mCW4lY\">La Promesa &amp; Co</a><br><a href=\"https://www.youtube.com/channel/UC\">Calva Louise - Topic</a><br>Nov 28, 2026, 10:16:39 PM EST<br></div>" +
                        "<div class=\"outer-cell x\"><p>YouTube<br></p><div>Watched <a href=\"https://www.youtube.com/watch?v=aaaaaaaaaaa\">Video</a><br>Nov 28, 2026, 1:00:00 AM EST<br></div>",
                ),
            )
        assertEquals(listOf("Cb0JZhdmjtg", "-AvYfjmM7ww", "7tNoSD0cei4"), data.likes.map { it.id })
        assertEquals("Kiss, Me", data.likes[2].title)
        assertEquals("Roy Bee, Julien", data.likes[2].artist)
        assertEquals(listOf(Takeout.Playlist("I'm on speed", listOf("hGM00mCW4lY"))), data.playlists)
        assertEquals(1, data.plays.size)
        assertEquals("La Promesa & Co", data.plays[0].song.title)
        assertEquals("Calva Louise", data.plays[0].song.artist)
        // 2026-11-28 22:16:39 EST = 2026-11-29 03:16:39 UTC, same as the PC parser's test
        assertEquals(1795922199000L, data.plays[0].at)
    }
}
