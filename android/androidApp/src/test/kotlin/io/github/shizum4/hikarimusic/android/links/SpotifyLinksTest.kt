package io.github.shizum4.hikarimusic.android.links

import io.github.shizum4.hikarimusic.android.ui.IncomingDestination
import io.github.shizum4.hikarimusic.shared.model.ArtistTiny
import io.github.shizum4.hikarimusic.shared.model.SongItem
import kotlinx.coroutines.runBlocking
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNull
import org.junit.Test

class SpotifyLinksTest {
    @Test
    fun acceptsOnlySupportedSpotifyHttpsLinks() {
        val id = "6rqhFgbbKwnb9MLmUQDhG6"
        assertNotNull(SpotifyLinks.parseLink("https://open.spotify.com/intl-es/track/$id?si=share"))
        assertNotNull(SpotifyLinks.parseLink("https://spotify.link/example"))
        assertEquals("https://open.spotify.com/track/$id", SpotifyLinks.parseLink("spotify:track:$id").toString())
        assertNull(SpotifyLinks.parseLink("spotify:episode:$id"))
        assertNull(SpotifyLinks.parseLink("https://open.spotify.com:8443/track/$id"))
        assertNull(SpotifyLinks.parseLink("https://open.spotify.com@example.org/track/$id"))
    }

    @Test
    fun resolvesArtistLinksForLibraryEditsWithoutChangingPlaybackLinks() =
        runBlocking {
            val id = "6rqhFgbbKwnb9MLmUQDhG6"
            val artist = "https://open.spotify.com/intl-es/artist/$id?si=share"
            assertEquals("spotify:artist:$id", SpotifyLinks.libraryUri(artist))
            assertEquals("spotify:track:$id", SpotifyLinks.libraryUri("spotify:track:$id"))
            assertNull(SpotifyLinks.parseLink(artist))
            assertNull(SpotifyLinks.libraryUri("https://open.spotify.com@example.org/artist/$id"))
            assertNull(SpotifyLinks.libraryUri("spotify:episode:$id"))
        }

    @Test
    fun decodesPublicMetadataAndRequiresTheRightArtist() {
        val metadata =
            requireNotNull(
                SpotifyLinks.extract(
                    SpotifyLinks.Kind.TRACK,
                    """
                    <meta property="og:title" content="A &amp; B">
                    <meta property="og:description" content="Example Artist · Album · Song">
                    """.trimIndent(),
                ),
            )
        assertEquals("A & B Example Artist", metadata.query)
        val song = SongItem("dQw4w9WgXcQ", "A & B", null, listOf(ArtistTiny(null, "Example Artist")), null)
        val wrong = song.copy(artists = listOf(ArtistTiny(null, "Wrong Artist")))
        assertNull(SpotifyLinks.match(metadata, listOf(wrong)))
        assertEquals(IncomingDestination.PlayVideo(song.id, null), SpotifyLinks.match(metadata, listOf(wrong, song)))
    }
}
